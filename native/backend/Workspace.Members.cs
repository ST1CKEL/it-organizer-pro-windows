using System.Security.Cryptography;
using System.Text.Json;
using Organizer.Team;

namespace Organizer;

public sealed partial class Workspace
{
    (TeamProfile Profile, TeamState State) Administration()
    {
        Require();
        if (selectedTeam is null) throw new InvalidOperationException("Gemeinsamen Arbeitsbereich auswählen.");
        var profile = Profile(selectedTeam.Profile);
        if (profile.Revoked || selectedTeam.Connection != "online") throw new InvalidOperationException("Vor der Mitgliederverwaltung den Dienststand aktualisieren.");
        if (selectedTeam.State.Members.Single(m => m.Id == profile.MemberId).Role != TeamRole.Admin)
            throw new TeamFailure(403, "ROLE_REQUIRED", "Nur die Administration verwaltet Mitglieder.");
        return (Json.Clone(profile), selectedTeam.State);
    }
    public async Task<object> InviteTeam(string name, string recipient, string role, int hours, bool confirmed)
    {
        if (!confirmed) throw new InvalidOperationException("Die Freigabe sämtlicher Geheimnisse und privater Schlüssel ausdrücklich bestätigen.");
        Validation.Text(name, 128, "Mitglied", true);
        if (name.Any(char.IsControl) || hours is < 1 or > 168) throw new InvalidDataException("Name oder Gültigkeit ist ungültig.");
        var assigned = role switch { "reader" => TeamRole.Reader, "editor" => TeamRole.Editor, "admin" => TeamRole.Admin, _ => throw new InvalidDataException("Unbekannte Rolle.") };
        return await ChangeMembers(new TeamPending
        {
            Kind = "invite", TargetId = Guid.NewGuid(), Name = name, Recipient = recipient, Role = assigned,
            InvitationToken = TeamStoreToken(), ExpiresAt = hours * 3600L,
        });
    }
    public Task<object> RevokeTeam(Guid member, bool confirmed)
    {
        if (!confirmed) throw new InvalidOperationException("Entzug des Teamzugangs ausdrücklich bestätigen.");
        return ChangeMembers(new TeamPending { Kind = "revoke", TargetId = member });
    }
    public Task<object> CancelTeamInvitation(Guid invitation, bool confirmed)
    {
        if (!confirmed) throw new InvalidOperationException("Abbrechen der Einladung ausdrücklich bestätigen.");
        return ChangeMembers(new TeamPending { Kind = "cancel", TargetId = invitation });
    }
    async Task<object> ChangeMembers(TeamPending pending)
    {
        var work = BeginWork(); await mutations.WaitAsync(work.Cancel);
        try
        {
            TeamProfile profile; TeamState state; byte[] plain;
            lock (gate)
            {
                Current(work); (profile, state) = Administration();
                if (editExpectation.Value is { } expected) RequireEditExpectation(expected.ContextId, expected.Revision);
                if (profile.Pending is not null) throw new InvalidOperationException("Zuerst den unbestätigten Teamvorgang prüfen.");
                if (pending.Kind == "invite") pending.ExpiresAt += state.ServerTime;
                pending.BaseRevision = state.Revision;
                ValidateMemberChange(profile, state, pending);
                plain = JsonSerializer.SerializeToUtf8Bytes(SharedPayload.From(data!), Json.Options);
            }
            byte[] cipher;
            try { cipher = await TeamCrypto.Encrypt(MemberRecipients(state, pending), plain, work.Cancel); }
            finally { CryptographicOperations.ZeroMemory(plain); }
            lock (gate)
            {
                Current(work); PersistPending(profile.Id, state, pending, cipher);
            }
            try { return await SendMemberChange(profile, state, pending, cipher, work); }
            catch (Exception exception) { RecordTeamFailure(profile.Id, work, exception); throw; }
        }
        finally { mutations.Release(); }
    }
    static void ValidateMemberChange(TeamProfile profile, TeamState state, TeamPending pending)
    {
        if (pending.Kind == "revoke")
        {
            if (pending.TargetId == profile.MemberId) throw new InvalidOperationException("Eine andere Administration kann deinen Teamzugang entziehen. Den lokalen Zugang kannst du getrennt entfernen.");
            var member = state.Members.SingleOrDefault(m => m.Id == pending.TargetId) ?? throw new InvalidDataException("Mitglied wurde nicht gefunden.");
            pending.Name = member.Name;
        }
        if (pending.Kind == "cancel")
        {
            var invitation = state.Invitations.SingleOrDefault(i => i.Id == pending.TargetId) ?? throw new InvalidDataException("Offene Einladung wurde nicht gefunden.");
            pending.Name = invitation.Name;
        }
    }
    static string[] MemberRecipients(TeamState state, TeamPending pending)
    {
        var members = state.Members.Where(m => pending.Kind != "revoke" || m.Id != pending.TargetId).Select(m => m.Recipient);
        var invitations = state.Invitations.Where(i => i.ExpiresAt > state.ServerTime && (pending.Kind != "cancel" || i.Id != pending.TargetId)).Select(i => i.Recipient);
        return members.Concat(invitations).Concat(pending.Kind == "invite" ? [pending.Recipient] : Array.Empty<string>()).Distinct().ToArray();
    }
    void PersistPending(Guid id, TeamState state, TeamPending pending, byte[] cipher)
    {
        WriteTeamFile(id, OutboxSuffix(pending, "base"), JsonSerializer.SerializeToUtf8Bytes(state, TeamJson.Options));
        WriteTeamFile(id, OutboxSuffix(pending, "draft"), cipher);
        var next = Json.Clone(store!); next.Teams.Single(p => p.Id == id).Pending = pending; SaveStore(next); catalogRevision++;
    }
    async Task<object> SendMemberChange(TeamProfile profile, TeamState state, TeamPending pending, byte[] cipher, Work work)
    {
        using var client = new TeamClient(profile.Address);
        _ = pending.Kind switch
        {
            "invite" => await client.Invite(profile.TeamId, profile.Token, pending.BaseRevision,
                new(pending.OperationId, pending.TargetId, pending.Name, pending.Role, pending.Recipient, TokenHash(pending.InvitationToken), pending.ExpiresAt, cipher), work.Cancel),
            "revoke" => await client.Revoke(profile.TeamId, pending.TargetId, profile.Token, pending.BaseRevision, new(pending.OperationId, cipher), work.Cancel),
            "cancel" => await client.CancelInvitation(profile.TeamId, pending.TargetId, profile.Token, pending.BaseRevision, new(pending.OperationId, cipher), work.Cancel),
            "write" => await client.Write(profile.TeamId, profile.Token, pending.BaseRevision, new(pending.OperationId, cipher), work.Cancel),
            _ => throw new InvalidOperationException("Diesen Einrichtungsvorgang mit den ursprünglichen Angaben erneut prüfen."),
        };
        // A lost earlier response may have been followed by further commits; always fetch current state.
        var latest = await client.Get(profile.TeamId, profile.Token, work.Cancel);
        var content = await Decode(profile, latest, work);
        lock (gate) { Current(work); CommitState(profile.Id, latest, content, clearPending: true); return Snapshot(); }
    }
    public async Task<object> RetryTeam(bool rebaseMembership = false, bool confirmed = false)
    {
        var work = BeginWork(); await mutations.WaitAsync(work.Cancel);
        try
        {
            TeamProfile profile; TeamState original; TeamPending pending;
            lock (gate)
            {
                Current(work);
                if (selectedTeam is null) throw new InvalidOperationException("Gemeinsamen Arbeitsbereich auswählen.");
                profile = Json.Clone(Profile(selectedTeam.Profile));
                pending = profile.Pending ?? throw new InvalidOperationException("Kein unbestätigter Vorgang vorhanden.");
                if (pending.Kind is "create" or "join") throw new InvalidOperationException("Einrichtung oder Beitritt mit den ursprünglichen Angaben erneut prüfen.");
                original = JsonSerializer.Deserialize<TeamState>(ReadTeamFile(profile.Id, OutboxSuffix(pending, "base")), TeamJson.Options)!;
            }
            var cipher = ReadTeamFile(profile.Id, OutboxSuffix(pending, "draft"), 41_000_000);
            if (rebaseMembership)
            {
                if (!confirmed || pending.Kind == "write") throw new InvalidOperationException("Mitgliederänderung ausdrücklich erneut bestätigen; Datenentwürfe zuerst vergleichen.");
                using var client = new TeamClient(profile.Address);
                original = await client.Get(profile.TeamId, profile.Token, work.Cancel);
                var content = await Decode(profile, original, work);
                if (original.Members.Single(m => m.Id == profile.MemberId).Role != TeamRole.Admin) throw new TeamFailure(403, "ROLE_REQUIRED", "Administration erforderlich.");
                ValidateMemberChange(profile, original, pending);
                if (pending.Kind == "invite" && pending.ExpiresAt <= original.ServerTime + 60) throw new InvalidOperationException("Einladung ist abgelaufen. Vorgang verwerfen und neu einladen.");
                var plain = JsonSerializer.SerializeToUtf8Bytes(SharedPayload.From(content), Json.Options);
                try { cipher = await TeamCrypto.Encrypt(MemberRecipients(original, pending), plain, work.Cancel); }
                finally { CryptographicOperations.ZeroMemory(plain); }
                pending.OperationId = Guid.NewGuid(); pending.BaseRevision = original.Revision; pending.Conflict = false;
                lock (gate) { Current(work); PersistPending(profile.Id, original, pending, cipher); }
            }
            try { return await SendMemberChange(profile, original, pending, cipher, work); }
            catch (Exception exception) { RecordTeamFailure(profile.Id, work, exception); throw; }
        }
        finally { mutations.Release(); }
    }
    public string TeamInvitationCode(Guid id)
    {
        lock (gate)
        {
            var (profile, state) = Administration();
            if (!state.Invitations.Any(i => i.Id == id && i.ExpiresAt > state.ServerTime)) throw new InvalidOperationException("Einladung ist nicht mehr offen.");
            var issued = profile.IssuedInvitations.SingleOrDefault(i => i.Id == id)
                ?? throw new InvalidOperationException("Der Einladungscode liegt nur auf dem Gerät, das die Einladung erstellt hat.");
            return Json.Write(new InvitationCode(profile.Address, profile.TeamId, id, issued.Token));
        }
    }
    public async Task<object> DiscardTeamPending(bool confirmed)
    {
        if (!confirmed) throw new InvalidOperationException("Verwerfen des lokalen Entwurfs ausdrücklich bestätigen.");
        var work = BeginWork(); await mutations.WaitAsync(work.Cancel);
        try
        {
            TeamProfile profile;
            lock (gate)
            {
                Current(work);
                if (selectedTeam is null) throw new InvalidOperationException("Gemeinsamen Arbeitsbereich auswählen.");
                profile = Json.Clone(Profile(selectedTeam.Profile));
                if (profile.Pending is null) return Snapshot();
            }
            using var client = new TeamClient(profile.Address);
            var latest = await client.Get(profile.TeamId, profile.Token, work.Cancel);
            var content = await Decode(profile, latest, work);
            lock (gate) { Current(work); CommitState(profile.Id, latest, content, clearPending: true); return Snapshot(); }
        }
        finally { mutations.Release(); }
    }
    public async Task<object> RemoveTeamProfile(Guid id, bool confirmed)
    {
        if (!confirmed) throw new InvalidOperationException("Lokalen Teamzugang und unbestätigte Entwürfe ausdrücklich entfernen. Dies entzieht keine Mitgliedschaft beim Dienst.");
        bool active;
        lock (gate) { Require(); active = selectedTeam?.Profile == id; }
        if (active) await SelectTeam(null);
        var work = BeginWork(); await mutations.WaitAsync(work.Cancel);
        try
        {
            lock (gate)
            {
                Current(work); _ = Profile(id);
                var next = Json.Clone(store!); next.Teams.RemoveAll(p => p.Id == id); SaveStore(next); catalogRevision++;
                return Snapshot();
            }
        }
        finally { mutations.Release(); }
    }
}
