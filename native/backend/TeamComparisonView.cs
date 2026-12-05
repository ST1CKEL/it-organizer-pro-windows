using System.Text.Json;
using System.Text.Json.Nodes;

namespace Organizer;

// Owns only SharedMerge's redacted comparison, never a decrypted vault or secret values.
public sealed class TeamComparisonView(SharedMerge.Comparison comparison)
{
    public const int EntryPageSize = 24, ConflictPageSize = 16, TextPageSize = 8192;
    const int PreviewSize = 1600;
    static readonly JsonSerializerOptions DisplayJson = new(Json.Options) { WriteIndented = true };
    readonly Dictionary<string, string> choices = new(StringComparer.Ordinal);
    readonly Dictionary<string, SharedMerge.Entry> entries = comparison.Entries.ToDictionary(e => e.Key, StringComparer.Ordinal);
    readonly Dictionary<string, SharedMerge.Conflict> conflicts = comparison.Conflicts.ToDictionary(c => c.Key, StringComparer.Ordinal);
    public int SelectedCount => choices.Count;
    public Dictionary<string, string> Choices() => new(choices, StringComparer.Ordinal);
    static string Text(JsonNode? value) => value is null ? "Nicht vorhanden"
        : value is JsonValue scalar && scalar.TryGetValue<string>(out var text) ? text : value.ToJsonString(DisplayJson);
    static (JsonNode? Value, bool Truncated) Preview(JsonNode? value)
    {
        var text = Text(value);
        if (text.Length <= PreviewSize) return (value, false);
        var end = PreviewSize;
        if (char.IsHighSurrogate(text[end - 1]) && char.IsLowSurrogate(text[end])) end--;
        return (JsonValue.Create(text[..end]), true);
    }
    static object Row(string key, string collection, string title, JsonNode? before, JsonNode? mine, JsonNode? theirs,
        bool localChanged = false, bool remoteChanged = false, string field = "", bool hidden = false)
    {
        var b = Preview(before); var m = Preview(mine); var t = Preview(theirs);
        return new { key, collection, title, localChanged, remoteChanged, field, hidden,
            before = b.Value, mine = m.Value, theirs = t.Value,
            valueInfo = new { before = new { truncated = b.Truncated }, mine = new { truncated = m.Truncated }, theirs = new { truncated = t.Truncated } } };
    }
    static void Offset(int offset, int count)
    {
        if (offset < 0 || offset > 0 && offset >= count) throw new InvalidDataException("Ungültige Vergleichsseite.");
    }
    public sealed record PageResult(int EntryOffset, int EntriesTotal, int ConflictOffset, int ConflictsTotal, object[] Entries, object[] Conflicts);
    public PageResult Page(int entryOffset, int conflictOffset)
    {
        Offset(entryOffset, comparison.Entries.Length); Offset(conflictOffset, comparison.Conflicts.Length);
        return new(entryOffset, comparison.Entries.Length, conflictOffset, comparison.Conflicts.Length,
            comparison.Entries.Skip(entryOffset).Take(EntryPageSize).Select(e => Row(e.Key, e.Collection, e.Title, e.Before, e.Mine, e.Theirs, e.LocalChanged, e.RemoteChanged)).ToArray(),
            comparison.Conflicts.Skip(conflictOffset).Take(ConflictPageSize).Select(c => Row(c.Key, c.Collection, c.Title, c.Before, c.Mine, c.Theirs, field: c.Field, hidden: c.Hidden)).ToArray());
    }
    public object Value(string kind, string key, string side, int offset)
    {
        JsonNode? node;
        if (kind == "entry" && entries.TryGetValue(key, out var entry)) node = side switch
        { "before" => entry.Before, "mine" => entry.Mine, "theirs" => entry.Theirs, _ => throw new InvalidDataException("Unbekannte Vergleichsspalte.") };
        else if (kind == "conflict" && conflicts.TryGetValue(key, out var conflict)) node = side switch
        { "before" => conflict.Before, "mine" => conflict.Mine, "theirs" => conflict.Theirs, _ => throw new InvalidDataException("Unbekannte Vergleichsspalte.") };
        else throw new InvalidDataException("Vergleichswert wurde nicht gefunden.");
        var text = Text(node); Offset(offset, text.Length);
        if (offset > 0 && char.IsLowSurrogate(text[offset]) && char.IsHighSurrogate(text[offset - 1])) offset--;
        var end = Math.Min(text.Length, offset + TextPageSize);
        if (end < text.Length && char.IsHighSurrogate(text[end - 1]) && char.IsLowSurrogate(text[end])) end--;
        return new { kind, key, side, offset, nextOffset = end, totalLength = text.Length, text = text[offset..end] };
    }
    public void Select(Dictionary<string, string> batch)
    {
        if (batch.Count > 128 || batch.Any(p => !conflicts.ContainsKey(p.Key) || p.Value is not ("mine" or "theirs")))
            throw new InvalidDataException("Ungültige Konfliktauswahl.");
        foreach (var pair in batch) choices[pair.Key] = pair.Value;
    }
}
