using System.Text.Json;
using System.Text.Json.Nodes;

namespace Organizer;

// Three-way merge on typed vault data. Responses show normal metadata; secrets never leave the backend.
public static class SharedMerge
{
    public sealed record Conflict(string Key, string Collection, string Title, string Field, JsonNode? Before, JsonNode? Mine, JsonNode? Theirs, bool Hidden);
    public sealed record Entry(string Key, string Collection, string Title, bool LocalChanged, bool RemoteChanged,
        JsonNode? Before, JsonNode? Mine, JsonNode? Theirs);
    public sealed record Comparison(Entry[] Entries, Conflict[] Conflicts);
    static readonly string[] Collections = ["servers", "keys", "credentials", "templates", "privateKeys", "attachments"];
    static string Escape(string value) => value.Replace("~", "~0", StringComparison.Ordinal).Replace("/", "~1", StringComparison.Ordinal);
    static JsonObject Node(WorkspaceData data) => JsonSerializer.SerializeToNode(SharedPayload.From(data), Json.Options)!.AsObject();
    static Dictionary<string, JsonNode?> Items(JsonNode? node) => node switch
    {
        JsonObject map => map.ToDictionary(p => p.Key, p => p.Value),
        JsonArray array => array.ToDictionary(n => n!["id"]!.GetValue<string>(), n => n),
        _ => throw new InvalidDataException("Unbekannte gemeinsame Sammlung."),
    };
    static string Title(string collection, string id, params JsonNode?[] nodes) =>
        nodes.Select(n => n?["name"]?.GetValue<string>()).FirstOrDefault(s => !string.IsNullOrEmpty(s)) ?? collection + " · " + id;
    static JsonNode? Public(string collection, JsonNode? node)
    {
        if (node is null) return null;
        if (collection == "privateKeys") return JsonValue.Create("Privates Schlüsselmaterial vorhanden (verborgen)");
        var result = node.DeepClone();
        if (collection == "credentials") result.AsObject().Remove("secret");
        if (collection == "attachments")
        {
            var content = result["content"]?.GetValue<string>(); result.AsObject().Remove("content");
            result["bytes"] = content is null ? 0 : content.Length / 4 * 3 - (content.EndsWith("==", StringComparison.Ordinal) ? 2 : content.EndsWith('=') ? 1 : 0);
        }
        return result;
    }
    static bool Keyed(params JsonArray[] arrays) => arrays.All(a => a.All(n => n is JsonObject o && o["id"] is JsonValue))
        && arrays.All(a => a.Select(n => n!["id"]!.GetValue<string>()).Distinct().Count() == a.Count);

    static JsonNode? MergeNode(JsonNode? before, JsonNode? mine, JsonNode? theirs, string path, string collection, string title,
        string field, List<Conflict> conflicts, IReadOnlyDictionary<string, string>? choices)
    {
        if (JsonNode.DeepEquals(mine, before)) return theirs?.DeepClone();
        if (JsonNode.DeepEquals(theirs, before) || JsonNode.DeepEquals(mine, theirs)) return mine?.DeepClone();
        if (before is JsonObject b && mine is JsonObject m && theirs is JsonObject t)
        {
            var merged = new JsonObject();
            foreach (var key in t.Select(p => p.Key).Concat(m.Select(p => p.Key)).Concat(b.Select(p => p.Key)).Distinct())
            {
                var value = MergeNode(b[key], m[key], t[key], path + "/" + Escape(key), collection, title,
                    field.Length == 0 ? key : field + "." + key, conflicts, choices);
                // Null is also the normal representation of an optional property.
                if (value is not null || t.ContainsKey(key) || m.ContainsKey(key)) merged[key] = value;
            }
            return merged;
        }
        if (before is JsonArray ba && mine is JsonArray ma && theirs is JsonArray ta && Keyed(ba, ma, ta))
        {
            var bm = Items(ba); var mm = Items(ma); var tm = Items(ta); var merged = new JsonArray();
            foreach (var id in tm.Keys.Concat(mm.Keys).Concat(bm.Keys).Distinct())
            {
                var nestedTitle = title;
                if (collection == "servers" && field is "notes" or "repositories" or "reminders")
                {
                    var label = new[] { tm.GetValueOrDefault(id), mm.GetValueOrDefault(id), bm.GetValueOrDefault(id) }
                        .Select(n => (n?["title"] ?? n?["name"])?.GetValue<string>()).FirstOrDefault(s => !string.IsNullOrEmpty(s));
                    if (label is not null) nestedTitle += " · " + label;
                }
                var value = MergeNode(bm.GetValueOrDefault(id), mm.GetValueOrDefault(id), tm.GetValueOrDefault(id), path + "/" + Escape(id),
                    collection, nestedTitle, field + "[" + id + "]", conflicts, choices);
                if (value is not null) merged.Add(value);
            }
            return merged;
        }
        var hidden = collection == "privateKeys" || collection == "credentials" && (field.Length == 0 || field == "secret")
            || collection == "attachments" && (field.Length == 0 || field == "content");
        JsonNode? View(JsonNode? value) => hidden ? value is null ? null : JsonValue.Create("Gespeicherter Inhalt (verborgen)")
            : field.Length == 0 ? Public(collection, value) : value?.DeepClone();
        conflicts.Add(new(path, collection, title, field.Length == 0 ? "Ganzer Eintrag" : field, View(before), View(mine), View(theirs), hidden));
        return choices is not null && choices.TryGetValue(path, out var choice) && choice == "mine" ? mine?.DeepClone() : theirs?.DeepClone();
    }
    static (JsonObject Merged, Comparison Comparison) Build(WorkspaceData before, WorkspaceData mine, WorkspaceData theirs, IReadOnlyDictionary<string, string>? choices)
    {
        var b = Node(before); var m = Node(mine); var t = Node(theirs); var merged = new JsonObject { ["version"] = 1 };
        var entries = new List<Entry>(); var conflicts = new List<Conflict>();
        foreach (var collection in Collections)
        {
            var bm = Items(b[collection]); var mm = Items(m[collection]); var tm = Items(t[collection]);
            var array = new JsonArray(); var map = new JsonObject();
            foreach (var id in tm.Keys.Concat(mm.Keys).Concat(bm.Keys).Distinct())
            {
                var bv = bm.GetValueOrDefault(id); var mv = mm.GetValueOrDefault(id); var tv = tm.GetValueOrDefault(id);
                var path = "/" + collection + "/" + Escape(id); var title = Title(collection, id, tv, mv, bv);
                var local = !JsonNode.DeepEquals(bv, mv); var remote = !JsonNode.DeepEquals(bv, tv);
                if (local || remote) entries.Add(new(path, collection, title, local, remote, Public(collection, bv), Public(collection, mv), Public(collection, tv)));
                var value = MergeNode(bv, mv, tv, path, collection, title, "", conflicts, choices);
                if (value is null) continue;
                if (t[collection] is JsonArray) array.Add(value); else map[id] = value;
            }
            merged[collection] = t[collection] is JsonArray ? array : map;
        }
        return (merged, new(entries.ToArray(), conflicts.ToArray()));
    }
    public static Comparison Compare(WorkspaceData before, WorkspaceData mine, WorkspaceData theirs) => Build(before, mine, theirs, null).Comparison;
    public static WorkspaceData Resolve(WorkspaceData before, WorkspaceData mine, WorkspaceData theirs, IReadOnlyDictionary<string, string> choices)
    {
        var (merged, comparison) = Build(before, mine, theirs, choices);
        if (choices.Count != comparison.Conflicts.Length || comparison.Conflicts.Any(c => !choices.TryGetValue(c.Key, out var value) || value is not ("mine" or "theirs")))
            throw new InvalidDataException("Jeden Konflikt ausdrücklich mit eigenem oder gemeinsamem Wert auflösen.");
        var payload = merged.Deserialize<SharedPayload>(Json.Options) ?? throw new InvalidDataException("Zusammengeführter Bestand fehlt.");
        return payload.ToData();
    }
}
