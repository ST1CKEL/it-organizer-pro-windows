using System.Text.Json.Serialization;
using Organizer.Team;

namespace Organizer;

// Internal local storage only. Backups and normal/MCP views use WorkspaceData, never this type.
public sealed class WorkspaceStore
{
    public int Version { get; set; } = 3;
    public WorkspaceData Local { get; set; } = new();
    public List<TeamProfile> Teams { get; set; } = [];
    [JsonIgnore] public bool NativeV3 { get; set; }

    public void MigrateBackupSettings()
    {
        var legacy = Teams.Where(profile => profile.BackupSettings is null).ToList();
        if (legacy.Count == 0) return;
        // The former device-wide timestamp cannot identify which joined workspace was backed up.
        if (legacy.Any(profile => profile.Joined))
        {
            Local.Settings.LastBackup = 0;
            Local.Settings.LastBackupPath = "";
            Local.Settings.LastAutomaticBackup = 0;
        }
        foreach (var profile in legacy)
        {
            profile.BackupSettings = Json.Clone(Local.Settings);
            profile.BackupSettings.LastBackup = 0;
            profile.BackupSettings.LastBackupPath = "";
            profile.BackupSettings.LastAutomaticBackup = 0;
        }
    }

    public void Check()
    {
        if (Version != 3 || Local is null || Teams is null || Teams.Count > 16
            || Teams.Any(t => t is null || t.Id == Guid.Empty) || Teams.Select(t => t.Id).Distinct().Count() != Teams.Count)
            throw new InvalidDataException("Unbekannter oder unvollständiger lokaler Arbeitsbereichsspeicher.");
        Validation.Check(Local);
        foreach (var profile in Teams) profile.Check();
    }
}

public sealed class TeamProfile
{
    public Guid Id { get; set; } = Guid.NewGuid();
    public Guid TeamId { get; set; }
    public Guid MemberId { get; set; } = Guid.NewGuid();
    public string Address { get; set; } = "";
    public string Name { get; set; } = "Vorbereiteter Zugang";
    public string MemberName { get; set; } = "";
    public string Recipient { get; set; } = "";
    public string Identity { get; set; } = "";
    public string Token { get; set; } = "";
    public bool Joined { get; set; }
    public bool Revoked { get; set; }
    public string CacheHash { get; set; } = "";
    public Settings? BackupSettings { get; set; }
    public List<HostPin> HostPins { get; set; } = [];
    public List<AuditEntry> Audit { get; set; } = [];
    public List<IssuedInvitation> IssuedInvitations { get; set; } = [];
    public TeamPending? Pending { get; set; }

    public void Check()
    {
        Validation.Text(Name, 128, "Arbeitsbereich", true);
        Validation.Text(MemberName, 128, "Mitglied");
        if (CacheHash is null || CacheHash.Length != 0 && (CacheHash.Length != 64 || !CacheHash.All(Uri.IsHexDigit)))
            throw new InvalidDataException("Ungültiger Verweis auf die lokale Teamkopie.");
        if (MemberId == Guid.Empty || HostPins is null || Audit is null || IssuedInvitations is null || IssuedInvitations.Count > 64 || Token is not { Length: 64 } || !Token.All(Uri.IsHexDigit)
            || Identity is not { Length: >= 20 and <= 200 } || !Identity.StartsWith("AGE-SECRET-KEY-1", StringComparison.Ordinal)
            || Recipient is not { Length: 62 } || !Recipient.StartsWith("age1", StringComparison.Ordinal)
            || Address is null || (Joined || Pending is not null) && (TeamId == Guid.Empty || Address.Length == 0))
            throw new InvalidDataException("Lokaler Teamzugang ist unvollständig.");
        if (Address.Length > 0) _ = TeamClient.ValidateAddress(Address);
        if (IssuedInvitations.Any(i => i.Id == Guid.Empty || i.Token is not { Length: 64 } || !i.Token.All(Uri.IsHexDigit))
            || IssuedInvitations.Select(i => i.Id).Distinct().Count() != IssuedInvitations.Count)
            throw new InvalidDataException("Lokale Einladungscodes sind ungültig.");
        if (Pending is { } pending && (pending.OperationId == Guid.Empty || pending.BaseRevision < 0
            || pending.Kind is not ("create" or "join" or "write" or "invite" or "revoke" or "cancel")))
            throw new InvalidDataException("Unbestätigter Teamvorgang ist ungültig.");
        Validation.Check(new WorkspaceData { HostPins = HostPins, Audit = Audit, Settings = BackupSettings ?? new Settings() });
    }
}

public sealed class IssuedInvitation
{
    public Guid Id { get; set; }
    public string Token { get; set; } = "";
}

public sealed class TeamPending
{
    public Guid OperationId { get; set; } = Guid.NewGuid();
    public string Kind { get; set; } = "write";
    public string InventoryDigest { get; set; } = "";
    public long BaseRevision { get; set; }
    public Guid TargetId { get; set; }
    public string Name { get; set; } = "";
    public TeamRole Role { get; set; }
    public string Recipient { get; set; } = "";
    public string InvitationToken { get; set; } = "";
    public long ExpiresAt { get; set; }
    public bool Conflict { get; set; }
}

// Explicit shared projection: no local settings, host confirmations, audit, tokens or age identities.
public sealed class SharedPayload
{
    public int Version { get; set; } = 1;
    public List<Server> Servers { get; set; } = [];
    public List<KeyRecord> Keys { get; set; } = [];
    public List<Credential> Credentials { get; set; } = [];
    public List<Server> Templates { get; set; } = [];
    public Dictionary<string, KeyMaterial> PrivateKeys { get; set; } = [];
    public Dictionary<string, Attachment> Attachments { get; set; } = [];

    public static SharedPayload From(WorkspaceData source) => Json.Clone(new SharedPayload
    {
        Servers = source.Servers, Keys = source.Keys, Credentials = source.Credentials,
        Templates = source.Templates, PrivateKeys = source.PrivateKeys, Attachments = source.Attachments,
    });
    public WorkspaceData ToData()
    {
        if (Version != 1) throw new InvalidDataException("Unbekanntes gemeinsames Bestandsformat.");
        var data = new WorkspaceData
        {
            Servers = Servers, Keys = Keys, Credentials = Credentials, Templates = Templates,
            PrivateKeys = PrivateKeys, Attachments = Attachments,
        };
        Validation.Check(data);
        return Json.Clone(data);
    }
}
