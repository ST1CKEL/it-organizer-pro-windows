using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Org.BouncyCastle.Crypto.Digests;
using Org.BouncyCastle.Crypto.Parameters;
using Org.BouncyCastle.Crypto.Signers;

namespace Organizer;

internal static class UpdateTests
{
    sealed class Routes : HttpMessageHandler
    {
        public readonly Dictionary<string, Func<HttpResponseMessage>> Responses = [];
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token)
        {
            var url = request.RequestUri!.AbsoluteUri;
            if (request.Method != HttpMethod.Get || !Responses.TryGetValue(url, out var respond))
                throw new Exception($"Unexpected network request: {request.Method} {url}");
            return Task.FromResult(respond());
        }
    }

    static HttpResponseMessage JsonResponse(object data, HttpStatusCode status = HttpStatusCode.OK) =>
        new(status) { Content = new StringContent(JsonSerializer.Serialize(data), Encoding.UTF8, "application/json") };

    public static async Task Run(string directory)
    {
        WindowsUpdatePackageTests.Run(directory);
        using var workspace = new Workspace(Path.Combine(directory, "update-test-vault"));
        workspace.Unlock("temporary-update-passphrase", true);
        using var routes = new Routes();
        var key = new Ed25519PrivateKeyParameters(RandomNumberGenerator.GetBytes(32), 0);
        var keyId = RandomNumberGenerator.GetBytes(8);
        var publicKey = Convert.ToBase64String([.. "Ed"u8, .. keyId, .. key.GeneratePublicKey().GetEncoded()]);
        var updates = new Updates(workspace, () => new HttpClient(routes, disposeHandler: false), publicKey);
        const string version = "1.2.0";
        var os = Updates.Os;
        var arch = Updates.Arch;
        var feed = $"https://update.kico-dev.de/v1/tauri/it-organizer-pro/{(os == "macos" ? "darwin" : os)}/{arch}/{Updates.Current}?channel=stable";
        var latest = $"https://update.kico-dev.de/v1/apps/it-organizer-pro/latest?os={os}&arch={arch}&channel=stable";
        var fileName = $"IT-Organizer-Pro-{version}-{os}-{arch}.{(os == "linux" ? "tar.gz" : "zip")}";
        var url = $"https://download.kico-dev.de/it-organizer-pro/{version}/{fileName}";
        var bytes = "test archive contents"u8.ToArray();
        var sha256 = Convert.ToHexString(SHA256.HashData(bytes));
        var identity = $"it-organizer-pro {version} {os} {arch}";
        var originalSignature = Sign(key, keyId, bytes, identity);
        Func<HttpResponseMessage> Offer(string address, string signature, string offered = version) =>
            () => JsonResponse(new { version = offered, url = address, signature, notes = "Test" });
        Func<HttpResponseMessage> Catalog(string address, string hash) => () => JsonResponse(new {
            schemaVersion = 1, appId = "it-organizer-pro", channel = "stable", version,
            platform = os, arch, url = address, sha256 = hash, size = bytes.Length
        });
        routes.Responses[feed] = Offer(url, originalSignature);
        routes.Responses[latest] = Catalog(url, sha256);
        routes.Responses[url] = () => new(HttpStatusCode.OK) { Content = new ByteArrayContent(bytes) };
        async Task<JsonElement> Check() => JsonSerializer.SerializeToElement(await updates.Check());
        var available = await Check();
        if (!available.GetProperty("available").GetBoolean() || available.GetProperty("fileName").GetString() != fileName)
            throw new Exception("Native update did not expose the selected signed Kico release");
        var path = Path.Combine(directory, fileName);
        var saved = JsonSerializer.SerializeToElement(await updates.Download(path));
        if (!saved.GetProperty("verified").GetBoolean() || !File.ReadAllBytes(path).SequenceEqual(bytes))
            throw new Exception("Native update download did not save authenticated bytes");

        var altered = bytes.ToArray();
        altered[0] ^= 1;
        routes.Responses[url] = () => new(HttpStatusCode.OK) { Content = new ByteArrayContent(altered) };
        await Fails(() => updates.Download(path), "verändert");
        routes.Responses[latest] = Catalog(url, Convert.ToHexString(SHA256.HashData(altered)));
        await Check();
        await Fails(() => updates.Download(path), "Signatur");
        if (!File.ReadAllBytes(path).SequenceEqual(bytes))
            throw new Exception("Rejected update overwrote destination");
        routes.Responses[url] = () => new(HttpStatusCode.Redirect);
        await Fails(() => updates.Download(path), "um");
        routes.Responses[latest] = Catalog(url + ".other", sha256);
        await Fails(() => Check(), "Katalogdaten");
        await Fails(() => updates.Download(path), "Zuerst");

        foreach (var address in new[] {
            url.Replace("https://", "http://"), url.Replace("kico-dev.de", "kico-dev.de.example"),
            url.Replace("it-organizer-pro/", "another-product/"), url + "?next=1",
            url.Replace($"/{version}/", "/1.0.0/"), url.Replace($"-{arch}.", "-different."),
        })
        {
            routes.Responses[feed] = Offer(address, originalSignature);
            await Fails(() => Check(), "Downloadadresse");
        }
        foreach (var wrong in new[] { $"another-product {version} {os} {arch}", $"it-organizer-pro 1.0.0 {os} {arch}", $"it-organizer-pro {version} {os} unknown" })
        {
            routes.Responses[feed] = Offer(url, Sign(key, keyId, bytes, wrong));
            await Fails(() => Check(), "Paketidentität");
        }
        routes.Responses[feed] = Offer(url, "", "1.0.0");
        await Fails(() => Check(), "nicht neuer");
        routes.Responses[feed] = Offer(url, "", "ungültig");
        await Fails(() => Check(), "Versionsnummer");
        routes.Responses[feed] = Offer(url, "keine-signatur");
        await Fails(() => Check(), "Paketsignatur");
        routes.Responses[feed] = () => new(HttpStatusCode.Redirect);
        await Fails(() => Check(), "um");
        routes.Responses[feed] = () => JsonResponse(new { error = "Endpunkt nicht gefunden." }, HttpStatusCode.NotFound);
        await Fails(() => Check(), "HTTP 404");
        routes.Responses[feed] = () => JsonResponse(new { error = "Kein passendes Tauri-Release gefunden." }, HttpStatusCode.NotFound);
        var unavailable = await Check();
        if (unavailable.GetProperty("available").GetBoolean() || !unavailable.GetProperty("message").GetString()!.Contains("veröffentlicht"))
            throw new Exception("Missing release was not distinguished from a successful current-version check");
        routes.Responses[feed] = () => new(HttpStatusCode.NoContent);
        var current = await Check();
        if (current.GetProperty("available").GetBoolean() || !current.GetProperty("message").GetString()!.Contains("keine neuere"))
            throw new Exception("Kico HTTP 204 contract not honored");
        Console.WriteLine("PASS Kico API: signed release, exact package bytes, identity, tampering, URL, redirects, stale selection, 404 and 204");
    }

    static async Task Fails(Func<Task> test, string reason)
    {
        try { await test(); }
        catch (Exception ex) when (ex.Message.Contains(reason, StringComparison.OrdinalIgnoreCase)) { return; }
        throw new Exception($"Missing update rejection: {reason}");
    }

    static string Sign(Ed25519PrivateKeyParameters key, byte[] keyId, byte[] bytes, string comment)
    {
        byte[] SignBytes(byte[] data)
        {
            var signer = new Ed25519Signer();
            signer.Init(true, key);
            signer.BlockUpdate(data, 0, data.Length);
            return signer.GenerateSignature();
        }
        var digest = new Blake2bDigest(512);
        digest.BlockUpdate(bytes, 0, bytes.Length);
        var hash = new byte[64];
        digest.DoFinal(hash, 0);
        var signature = SignBytes(hash);
        var packet = Convert.ToBase64String([.. "ED"u8, .. keyId, .. signature]);
        var global = Convert.ToBase64String(SignBytes([.. signature, .. Encoding.UTF8.GetBytes(comment)]));
        return Convert.ToBase64String(Encoding.UTF8.GetBytes($"untrusted comment: test\n{packet}\ntrusted comment: {comment}\n{global}\n"));
    }
}
