using System.Text.Json;
using System.Text.Json.Serialization;

namespace Organizer.Team;

public enum TeamRole { Reader, Editor, Admin }

public sealed record PublicMember(Guid Id, string Name, TeamRole Role, string Recipient);
public sealed record PublicInvitation(Guid Id, string Name, TeamRole Role, string Recipient, long ExpiresAt);
public sealed record TeamState(Guid Id, string Name, long Revision, byte[] Ciphertext,
    PublicMember[] Members, PublicInvitation[] Invitations, long ServerTime);
public sealed record TeamHead(Guid Id, string Name, long Revision,
    PublicMember[] Members, PublicInvitation[] Invitations, long ServerTime);
public sealed record CommitReceipt(long Revision, bool AlreadyApplied = false);
public sealed record CreateTeam(Guid Id, string Name, Guid MemberId, string MemberName,
    string Recipient, string TokenHash, byte[] Ciphertext);
public sealed record WriteTeam(Guid OperationId, byte[] Ciphertext);
public sealed record InviteMember(Guid OperationId, Guid InvitationId, string Name, TeamRole Role,
    string Recipient, string TokenHash, long ExpiresAt, byte[] Ciphertext);
public sealed record AcceptInvitation(Guid MemberId, string TokenHash, string Recipient);
public sealed record MembershipChange(Guid OperationId, byte[] Ciphertext);
public sealed record TeamError(string Code, string Message);

public static class TeamJson
{
    public static JsonSerializerOptions Options { get; } = new(JsonSerializerDefaults.Web)
    {
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
        MaxDepth = 32,
        Converters = { new JsonStringEnumConverter<TeamRole>(JsonNamingPolicy.CamelCase, false) },
    };
    public static T Clone<T>(T value) =>
        JsonSerializer.Deserialize<T>(JsonSerializer.SerializeToUtf8Bytes(value, Options), Options)!;
}

public sealed class TeamFailure(int status, string code, string message) : Exception(message)
{
    public int Status { get; } = status;
    public string Code { get; } = code;
}
