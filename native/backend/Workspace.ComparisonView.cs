namespace Organizer;

public sealed partial class Workspace
{
    sealed record ComparisonSession(Guid Id, Guid Profile, int Generation, Guid PendingId, long BaseRevision, long RemoteRevision, TeamComparisonView View);
    ComparisonSession? comparisonSession;
    ComparisonSession ComparisonFor(Guid id)
    {
        Require(); DemandReadableTeam();
        if (comparisonSession is not { } session || session.Id != id || session.Generation != generation
            || selectedTeam?.Profile != session.Profile || Profile(session.Profile).Pending?.OperationId != session.PendingId
            || selectedTeam.State.Revision != session.RemoteRevision)
            throw new InvalidOperationException("Der Vergleich ist nicht mehr aktuell. Vergleich aktualisieren; der gespeicherte Entwurf bleibt erhalten.");
        return session;
    }
    object ComparisonPage(ComparisonSession session, int entryOffset, int conflictOffset)
    {
        var page = session.View.Page(entryOffset, conflictOffset);
        return new { comparisonId = session.Id, pendingId = session.PendingId, baseRevision = session.BaseRevision,
            currentRevision = session.RemoteRevision, page.EntryOffset, page.EntriesTotal, page.ConflictOffset, page.ConflictsTotal, page.Entries, page.Conflicts };
    }
    public object TeamComparisonPage(Guid id, int entryOffset, int conflictOffset)
    {
        var work = BeginWork(); ComparisonSession session;
        lock (gate) session = ComparisonFor(id);
        var page = ComparisonPage(session, entryOffset, conflictOffset);
        lock (gate) { Current(work); _ = ComparisonFor(id); return page; }
    }
    public object TeamComparisonValue(Guid id, string kind, string key, string side, int offset)
    {
        var work = BeginWork(); ComparisonSession session;
        lock (gate) session = ComparisonFor(id);
        var value = session.View.Value(kind, key, side, offset);
        lock (gate) { Current(work); _ = ComparisonFor(id); return new { comparisonId = id, value }; }
    }
    public object TeamComparisonChoices(Guid id, Dictionary<string, string> choices)
    {
        lock (gate)
        {
            var session = ComparisonFor(id); session.View.Select(choices);
            return new { comparisonId = id, selectedCount = session.View.SelectedCount };
        }
    }
    public Task<object> ResolveTeamComparison(Guid id, bool confirmed) => ResolveTeamDraft(Guid.Empty, 0, [], confirmed, id);
}
