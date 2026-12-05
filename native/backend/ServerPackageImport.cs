namespace Organizer;

internal static class ServerPackageImport
{
    internal sealed record MatchResult(Server Source, Server? Existing, bool Ambiguous);
    internal sealed record Result(int Added, int Replaced, int Skipped);

    internal static MatchResult[] Match(WorkspaceData local, WorkspaceData package)
    {
        var byId = local.Servers.ToDictionary(s => s.Id);
        var byName = local.Servers.ToLookup(s => s.Name, StringComparer.OrdinalIgnoreCase);
        return package.Servers.Select(server =>
        {
            var matches = byName[server.Name].ToHashSet();
            if (byId.TryGetValue(server.Id, out var sameId))
                matches.Add(sameId);
            return new MatchResult(server, sameId ?? matches.FirstOrDefault(), matches.Count > 1);
        }).ToArray();
    }

    internal static object[] ReplaceImpact(WorkspaceData local, WorkspaceData package)
    {
        var existingCredentials = local.Credentials.ToLookup(c => c.ServerId);
        var incomingCredentials = package.Credentials.ToLookup(c => c.ServerId);
        return Match(local, package).Where(item => item.Existing is not null).Select(item =>
        {
            var target = item.Existing!;
            var credentials = existingCredentials[target.Id].ToArray();
            var retainedIds = credentials.Select(c => c.Id).ToHashSet();
            var incoming = incomingCredentials[item.Source.Id].ToArray();
            var repositories = item.Source.Repositories.Select(r => r.Id).ToHashSet();
            return new
            {
                name = target.Name, localNotes = target.Notes.Count, packageNotes = item.Source.Notes.Count,
                localRepositories = target.Repositories.Count, packageRepositories = item.Source.Repositories.Count,
                localCredentials = credentials.Length, packageCredentials = incoming.Length,
                additionalCredentials = incoming.Count(c => !retainedIds.Contains(c.Id)),
                detachedCredentials = credentials.Count(c => c.RepositoryId.Length > 0 && !repositories.Contains(c.RepositoryId)),
            };
        }).ToArray();
    }

    internal static Result Apply(WorkspaceData local, WorkspaceData package, string mode, bool keepCredentials)
    {
        var matches = Match(local, package);
        var usedNames = local.Servers.Select(s => s.Name).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var selected = mode == "skip"
            ? matches.Where(m => m.Existing is null && usedNames.Add(m.Source.Name)).ToArray()
            : matches;
        var replace = mode == "replace";
        if (replace && (selected.Any(m => m.Ambiguous)
            || selected.Where(m => m.Existing is not null).GroupBy(m => m.Existing!.Id).Any(g => g.Count() > 1)
            || selected.GroupBy(m => m.Source.Name, StringComparer.OrdinalIgnoreCase).Any(g => g.Count() > 1)))
            throw new InvalidDataException("Mehrdeutige Serverzuordnung. Vor dem Ersetzen die Namen und Kennungen prüfen.");

        var referencedKeys = selected.SelectMany(m => m.Source.Repositories.Select(r => r.KeyId).Append(m.Source.KeyId)).ToHashSet();
        var keys = package.Servers.Count == 0 ? package.Keys : package.Keys.Where(k => referencedKeys.Contains(k.Id));
        var keyMap = ImportKeys(local, package, keys);
        var serverMap = new Dictionary<string, string>();
        var fileMap = new Dictionary<string, string>();
        var removedFiles = new HashSet<string>();
        var sourceCredentials = package.Credentials.ToLookup(c => c.ServerId);
        var replaced = 0;
        foreach (var match in selected)
        {
            var server = match.Source;
            var sourceId = server.Id;
            var target = replace ? match.Existing : null;
            server.Id = target?.Id ?? Guid.NewGuid().ToString("N");
            serverMap.Add(sourceId, server.Id);
            if (target is not null)
            {
                local.Servers.Remove(target);
                removedFiles.UnionWith(target.Notes.SelectMany(n => n.Attachments).Select(f => f.Id));
                replaced++;
            }
            if (mode == "copy")
                server.Name = CopyName(server.Name, usedNames);
            server.KeyId = keyMap.GetValueOrDefault(server.KeyId, "");
            var retainedRepositories = target?.Repositories.Select(r => r.Id).ToHashSet() ?? [];
            var repositoryMap = new Dictionary<string, string>();
            foreach (var repository in server.Repositories)
            {
                var oldId = repository.Id;
                if (!retainedRepositories.Contains(oldId))
                    repository.Id = Guid.NewGuid().ToString("N");
                repositoryMap.Add(oldId, repository.Id);
                repository.KeyId = keyMap.GetValueOrDefault(repository.KeyId, "");
            }
            foreach (var note in server.Notes)
            {
                for (var i = 0; i < note.Attachments.Count; i++)
                {
                    var file = note.Attachments[i];
                    if (!fileMap.TryGetValue(file.Id, out var newId))
                    {
                        newId = Guid.NewGuid().ToString("N");
                        fileMap.Add(file.Id, newId);
                        local.Attachments.Add(newId, package.Attachments[file.Id]);
                    }
                    note.Attachments[i] = file with { Id = newId };
                }
            }
            ImportCredentials(local, server, sourceCredentials[sourceId], repositoryMap, keepCredentials && target is not null);
            server.History.Add(new("Serverpaket importiert", DateTime.Today.ToString("yyyy-MM-dd")));
            local.Servers.Add(server);
        }
        foreach (var item in selected)
            if (item.Source.Vnc is { GatewayId.Length: > 0 } profile)
                profile.GatewayId = serverMap.GetValueOrDefault(profile.GatewayId, "unresolved");
        if (removedFiles.Count > 0)
        {
            removedFiles.ExceptWith(local.Servers.SelectMany(s => s.Notes).SelectMany(n => n.Attachments).Select(f => f.Id));
            foreach (var id in removedFiles)
                local.Attachments.Remove(id);
        }
        return new(selected.Length, replaced, matches.Length - selected.Length);
    }

    static string CopyName(string name, HashSet<string> used)
    {
        var candidate = name;
        for (var number = 2; !used.Add(candidate); number++)
        {
            var suffix = $" ({number})";
            var length = Math.Min(name.Length, 100 - suffix.Length);
            if (char.IsHighSurrogate(name[length - 1])) length--;
            candidate = name[..length] + suffix;
        }
        return candidate;
    }

    static Dictionary<string, string> ImportKeys(WorkspaceData local, WorkspaceData package, IEnumerable<KeyRecord> keys)
    {
        var byFingerprint = local.Keys.Where(k => k.Fingerprint.Length > 0).ToLookup(k => k.Fingerprint)
            .ToDictionary(g => g.Key, g => g.First());
        var map = new Dictionary<string, string>();
        foreach (var key in keys)
        {
            var sourceId = key.Id;
            if (!byFingerprint.TryGetValue(key.Fingerprint, out var target))
            {
                target = key;
                target.Id = Guid.NewGuid().ToString("N");
                local.Keys.Add(target);
                if (key.Fingerprint.Length > 0) byFingerprint.Add(key.Fingerprint, target);
            }
            map.Add(sourceId, target.Id);
            if (package.PrivateKeys.TryGetValue(sourceId, out var material))
                local.PrivateKeys[target.Id] = material;
        }
        return map;
    }

    static void ImportCredentials(WorkspaceData local, Server server, IEnumerable<Credential> incoming,
        Dictionary<string, string> repositories, bool keep)
    {
        var credentials = new Dictionary<string, string>();
        if (keep)
        {
            foreach (var credential in local.Credentials.Where(c => c.ServerId == server.Id))
            {
                credentials.Add(credential.Id, credential.Id);
                credential.RepositoryId = repositories.GetValueOrDefault(credential.RepositoryId, "");
            }
        }
        else
            local.Credentials.RemoveAll(c => c.ServerId == server.Id);
        foreach (var credential in incoming)
        {
            if (credentials.ContainsKey(credential.Id)) continue;
            var newId = Guid.NewGuid().ToString("N");
            credentials.Add(credential.Id, newId);
            credential.Id = newId;
            credential.ServerId = server.Id;
            credential.RepositoryId = repositories.GetValueOrDefault(credential.RepositoryId, "");
            local.Credentials.Add(credential);
        }
        if (server.Vnc is { CredentialId.Length: > 0 } profile)
            profile.CredentialId = credentials.GetValueOrDefault(profile.CredentialId, "unresolved");
    }
}
