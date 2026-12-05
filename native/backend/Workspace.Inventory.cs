using System.Security.Cryptography;
using System.Text.Json;

namespace Organizer;

public sealed partial class Workspace
{
    public sealed record InventorySelection(string[] Servers, string[] Fields, Dictionary<string, string[]> Notes);
    static readonly HashSet<string> InventoryFields = ["project", "environment", "os", "role", "purpose", "owner", "network", "services"];

    SharedPayload ProjectInventory(Guid profileId, InventorySelection selection)
    {
        Require();
        var profile = Profile(profileId);
        if (selectedTeam is not null || profile.Joined || profile.Pending is not null)
            throw new InvalidOperationException("Das Inventar im lokalen Bestand mit einem neuen Teamzugang vorbereiten.");
        if (selection.Servers is not { Length: > 0 and <= 10000 } || selection.Fields is null || selection.Notes is null)
            throw new InvalidDataException("Mindestens einen lokalen Server für das Inventar auswählen.");
        var servers = selection.Servers.ToHashSet();
        var fields = selection.Fields.ToHashSet(StringComparer.Ordinal);
        if (!fields.IsSubsetOf(InventoryFields) || selection.Notes.Keys.Any(id => !servers.Contains(id)))
            throw new InvalidDataException("Ungültige Felder oder Notizzuordnung für das Inventar.");
        var result = new SharedPayload();
        foreach (var source in store!.Local.Servers.Where(s => servers.Contains(s.Id)))
        {
            var server = new Server
            {
                Id = source.Id, Name = source.Name, Host = source.Host, Port = source.Port, Protocol = source.Protocol,
                Project = fields.Contains("project") ? source.Project : "Inventar",
                Environment = fields.Contains("environment") ? source.Environment : "",
                Os = fields.Contains("os") ? source.Os : "", Role = fields.Contains("role") ? source.Role : "",
                Purpose = fields.Contains("purpose") ? source.Purpose : "", Owner = fields.Contains("owner") ? source.Owner : "",
                Network = fields.Contains("network") ? source.Network : "", Services = fields.Contains("services") ? [.. source.Services] : [],
                Source = "Inventarfreigabe",
            };
            if (selection.Notes.TryGetValue(source.Id, out var selected))
            {
                if (selected is null) throw new InvalidDataException("Ungültige Notizauswahl.");
                var notes = selected.ToHashSet();
                foreach (var note in source.Notes.Where(n => notes.Contains(n.Id)))
                    server.Notes.Add(new Note { Id = note.Id, Title = note.Title, Text = note.Text,
                        Date = note.Date, Archived = note.Archived, Source = "Inventarfreigabe" });
                if (server.Notes.Count != notes.Count)
                    throw new InvalidDataException("Ausgewählte Notiz fehlt. Inventar erneut prüfen.");
            }
            result.Servers.Add(server);
        }
        if (result.Servers.Count != servers.Count)
            throw new InvalidDataException("Ausgewählter Server fehlt. Inventar erneut prüfen.");
        return result;
    }

    public object PreviewInventory(Guid profileId, InventorySelection selection)
    {
        lock (gate)
        {
            var payload = ProjectInventory(profileId, selection);
            var bytes = JsonSerializer.SerializeToUtf8Bytes(payload, Json.Options);
            try { return new { digest = Convert.ToHexStringLower(SHA256.HashData(bytes)), selection, payload.Servers }; }
            finally { CryptographicOperations.ZeroMemory(bytes); }
        }
    }
}
