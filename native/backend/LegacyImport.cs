using System.Diagnostics;
using System.Text.Json;

namespace Organizer;

/// <summary>Reads backups from releases 0.3–0.6. Never opens the existing app's live vault.</summary>
public static class LegacyImport
{
    public static WorkspaceData Read(string path, string password)
    {
        CryptoStore.SafePath(path);
        var exe = Path.Combine(
            AppContext.BaseDirectory,
            OperatingSystem.IsWindows() ? "itop-legacy-import.exe" : "itop-legacy-import"
        );
        var start = new ProcessStartInfo(exe)
        {
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        using var process = Process.Start(start) ?? throw new IOException("Importmodul fehlt.");
        // Secret travels only through an anonymous pipe, never command line or temporary file.
        var output = Protocol.ReadBounded(
            process.StandardOutput,
            25_000_000,
            CancellationToken.None
        );
        var errors = Protocol.ReadBounded(process.StandardError, 4096, CancellationToken.None);
        process.StandardInput.Write(Json.Write(new { path, password }));
        process.StandardInput.Close();
        try
        {
            if (!process.WaitForExit(120000))
                throw new IOException("Altdaten-Import hat das Zeitlimit überschritten.");
            if (process.ExitCode != 0)
                throw new InvalidDataException(errors.GetAwaiter().GetResult());
            using var document = JsonDocument.Parse(output.GetAwaiter().GetResult());
            return ConvertArchive(document.RootElement);
        }
        finally
        {
            if (!process.HasExited)
                process.Kill(true);
        }
    }

    public static WorkspaceData ConvertArchive(JsonElement archive)
    {
        if (
            Api.S(archive, "format")
                is not "it-organizer-complete-backup"
                    and not "it-organizer-server-package"
            || archive.GetProperty("version").GetInt32() != 1
        )
            throw new InvalidDataException("Keine unterstützte Altsicherung.");
        var catalog = archive.GetProperty("catalog");
        if (catalog.GetProperty("version").GetInt32() != 1)
            throw new InvalidDataException("Unbekannte Katalogversion.");
        var d = new WorkspaceData
        {
            Servers = Api.D<List<Server>>(catalog, "servers"),
            Keys = Api.D<List<KeyRecord>>(catalog, "keys"),
        };
        if (catalog.TryGetProperty("templates", out var templates))
            d.Templates = Json.Read<List<Server>>(templates.GetRawText());
        if (
            archive.TryGetProperty("vault", out var vault)
            && vault.ValueKind == JsonValueKind.Object
        )
            foreach (var item in vault.GetProperty("entries").EnumerateArray())
            {
                var id = Api.S(item, "id");
                var pem = Api.S(item, "private_key");
                var key = Keys.Parse(pem, "", "");
                var record = d.Keys.Single(k => k.Id == id);
                if (record.Fingerprint != key.Fingerprint)
                    throw new InvalidDataException(
                        "Altsicherung: Schlüsselzuordnung stimmt nicht."
                    );
                record.PublicKey = key.PublicKey;
                d.PrivateKeys.Add(id, new(pem, ""));
            }
        if (
            archive.TryGetProperty("credentials", out var credentials)
            && credentials.ValueKind == JsonValueKind.Object
        )
            d.Credentials = Api.D<List<Credential>>(credentials, "entries");
        if (
            archive.TryGetProperty("attachments", out var attachments)
            && attachments.ValueKind == JsonValueKind.Object
        )
            foreach (var entry in attachments.EnumerateObject())
            {
                var bytes = entry
                    .Value.GetProperty("bytes")
                    .EnumerateArray()
                    .Select(b => b.GetByte())
                    .ToArray();
                if (entry.Value.GetProperty("size").GetInt64() != bytes.LongLength)
                    throw new InvalidDataException("Altsicherung: Anhanggröße stimmt nicht.");
                d.Attachments.Add(entry.Name, new(Api.S(entry.Value, "name"), bytes));
            }
        if (
            archive.TryGetProperty("host_pins", out var pins)
            && pins.ValueKind == JsonValueKind.Array
        )
            foreach (var pin in pins.EnumerateArray())
            {
                var key = pin.GetProperty("key");
                var fingerprint = Api.S(key, "fingerprint");
                if (Keys.Public(Api.S(key, "public_key"), "").Fingerprint != fingerprint)
                    throw new InvalidDataException("Altsicherung: Hostschlüssel stimmt nicht.");
                d.HostPins.Add(
                    new(
                        Api.S(pin, "host"),
                        pin.GetProperty("port").GetInt32(),
                        fingerprint,
                        pin.GetProperty("confirmed_at").GetInt64()
                    )
                );
            }
        if (
            archive.TryGetProperty("audit", out var audit)
            && audit.ValueKind == JsonValueKind.Array
        )
            foreach (var entry in audit.EnumerateArray())
                d.Audit.Add(
                    new(
                        entry.GetProperty("time").GetInt64(),
                        Api.S(entry, "serverId"),
                        Api.S(entry, "client"),
                        Api.S(entry, "action"),
                        Api.S(entry, "result"),
                        Api.S(entry, "commandHash")
                    )
                );
        if (
            archive.TryGetProperty("security", out var security)
            && security.ValueKind == JsonValueKind.Object
            && security.TryGetProperty("idleMinutes", out var minutes)
        )
            d.Settings.IdleMinutes = minutes.GetInt32();
        Validation.Check(d);
        return d;
    }
}
