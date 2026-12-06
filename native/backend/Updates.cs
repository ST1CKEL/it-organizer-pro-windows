using System.Net;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Org.BouncyCastle.Crypto.Digests;
using Org.BouncyCastle.Crypto.Parameters;
using Org.BouncyCastle.Crypto.Signers;

namespace Organizer;

public sealed class Updates
{
    const string AppId = "it-organizer-pro";
    const string UpdateOrigin = "https://update.kico-dev.de";
    const string DownloadOrigin = "https://download.kico-dev.de";
    internal static string Os => OperatingSystem.IsMacOS() ? "macos"
        : OperatingSystem.IsWindows() ? "windows"
        : OperatingSystem.IsLinux() ? "linux"
        : throw new PlatformNotSupportedException("Für dieses Betriebssystem gibt es kein Update-Paket.");
    internal static string Arch => RuntimeInformation.ProcessArchitecture switch
    {
        Architecture.X64 => "x86_64",
        Architecture.Arm64 => "aarch64",
        _ => throw new PlatformNotSupportedException("Für diese Prozessorarchitektur gibt es kein Update-Paket."),
    };
    public static string Feed => FeedFor(Current);
    static string FeedFor(string current) => $"{UpdateOrigin}/v1/tauri/{AppId}/{(Os == "macos" ? "darwin" : Os)}/{Arch}/{current}?channel=stable";
    internal static string Latest => $"{UpdateOrigin}/v1/apps/{AppId}/latest?os={Os}&arch={Arch}&channel=stable";
    public const string PublicKey = "RWSbjDZ6jskBvBmclv/BfBliaeYlXm2ViIplpmVO3lNQVMfSMEs7gZSg";
    public static readonly string Current = typeof(Updates).Assembly.GetName().Version!.ToString(3);
    readonly SemaphoreSlim gate = new(1);
    readonly Workspace? workspace;
    readonly string installedVersion;
    readonly Func<HttpClient> createClient;
    readonly string publicKey;
    sealed record SignedDigest(Ed25519PublicKeyParameters Key, byte[] Signature, string Comment);
    sealed record Package(string Version, string Url, string Sha256, int Size, SignedDigest Digest);
    Package? pending;

    public Updates(Workspace workspace) : this(workspace, Client, PublicKey) { }

    internal Updates(Workspace? workspace, Func<HttpClient> createClient, string publicKey, string? installedVersion = null)
    {
        this.workspace = workspace;
        this.installedVersion = installedVersion ?? Current;
        this.createClient = createClient;
        this.publicKey = publicKey;
    }

    static HttpClient Client() =>
        new(new HttpClientHandler { AllowAutoRedirect = false })
        {
            Timeout = TimeSpan.FromMinutes(5),
        };

    static async Task<byte[]> Get(HttpClient client, string url, int max, CancellationToken token, string file)
    {
        using var response = await client.GetAsync(
            url,
            HttpCompletionOption.ResponseHeadersRead,
            token
        );
        return await Read(response, max, token, file);
    }

    static async Task<byte[]> Read(HttpResponseMessage response, int max, CancellationToken token, string file)
    {
        if ((int)response.StatusCode is >= 300 and < 400)
            throw new InvalidDataException(
                $"kico-dev.de leitet den Abruf von {file} um. Für Updates ist eine direkte HTTPS-Verbindung erforderlich."
            );
        if (response.StatusCode != HttpStatusCode.OK)
            throw new HttpRequestException(
                $"{file} konnte von kico-dev.de nicht geladen werden (HTTP {(int)response.StatusCode}).",
                null,
                response.StatusCode
            );
        if (string.Equals(response.Content.Headers.ContentType?.MediaType, "text/html", StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException($"kico-dev.de liefert für {file} eine Webseite. Der Update-Kanal ist nicht verfügbar.");
        return await ReadBody(response.Content, max, token);
    }

    static async Task<byte[]> ReadBody(HttpContent content, int max, CancellationToken token)
    {
        if (content.Headers.ContentLength > max)
            throw new InvalidDataException("Download ist zu groß.");
        await using var stream = await content.ReadAsStreamAsync(token);
        using var result = new MemoryStream();
        var buffer = new byte[65536];
        int count;
        while ((count = await stream.ReadAsync(buffer, token)) > 0)
        {
            if (result.Length + count > max)
                throw new InvalidDataException("Download überschreitet das Größenlimit.");
            result.Write(buffer, 0, count);
        }
        return result.ToArray();
    }

    static bool VerifyEd25519(Ed25519PublicKeyParameters key, byte[] message, byte[] signature)
    {
        var verifier = new Ed25519Signer();
        verifier.Init(false, key);
        verifier.BlockUpdate(message, 0, message.Length);
        return verifier.VerifySignature(signature);
    }

    // The global signature authenticates the release identity and the package signature
    // even before the user chooses a local destination.
    static SignedDigest AuthenticateSignature(string signature, string publicKey)
    {
        var lines = signature.Replace("\r", "").TrimEnd('\n').Split('\n');
        if (
            lines.Length != 4
            || !lines[0].StartsWith("untrusted comment: ")
            || !lines[2].StartsWith("trusted comment: ")
        )
            throw new InvalidDataException("Ungültiges Signaturformat.");
        var pub = Convert.FromBase64String(publicKey);
        var sig = Convert.FromBase64String(lines[1]);
        var global = Convert.FromBase64String(lines[3]);
        if (
            pub.Length != 42
            || pub[0] != 'E'
            || pub[1] != 'd'
            || sig.Length != 74
            || sig[0] != 'E'
            || sig[1] != 'D'
            || !sig.AsSpan(2, 8).SequenceEqual(pub.AsSpan(2, 8))
            || global.Length != 64
        )
            throw new InvalidDataException("Signaturschlüssel oder Algorithmus stimmt nicht.");
        var raw = sig[10..];
        var key = new Ed25519PublicKeyParameters(pub, 10);
        var comment = lines[2][17..];
        if (!VerifyEd25519(key, raw.Concat(Encoding.UTF8.GetBytes(comment)).ToArray(), global))
            throw new InvalidDataException("Digitale Signatur ist ungültig.");
        return new(key, raw, comment);
    }

    static void VerifyContent(byte[] bytes, SignedDigest signature)
    {
        var digest = new Blake2bDigest(512);
        digest.BlockUpdate(bytes, 0, bytes.Length);
        var hash = new byte[64];
        digest.DoFinal(hash, 0);
        if (!VerifyEd25519(signature.Key, hash, signature.Signature))
            throw new InvalidDataException("Die Signatur des Update-Pakets ist ungültig.");
    }

    public static void Verify(byte[] bytes, string signature, string publicKey = PublicKey) =>
        VerifyContent(bytes, AuthenticateSignature(signature, publicKey));

    static SignedDigest ReleaseSignature(string encoded, string version, string key)
    {
        if (encoded.Length is 0 or > 16000)
            throw new InvalidDataException("Die Paketsignatur im Update-Angebot fehlt oder ist zu groß.");
        try
        {
            var text = Encoding.UTF8.GetString(Convert.FromBase64String(encoded));
            var signed = AuthenticateSignature(text, key);
            if (signed.Comment != $"{AppId} {version} {Os} {Arch}")
                throw new InvalidDataException("Die signierte Paketidentität passt nicht zu Produkt, Version oder Plattform.");
            return signed;
        }
        catch (FormatException e)
        {
            throw new InvalidDataException("Ungültiges Format der Paketsignatur.", e);
        }
    }

    object Unavailable(string message) => new { available = false, current = installedVersion, message };

    public async Task<object> Check()
    {
        if (!await gate.WaitAsync(0))
            throw new InvalidOperationException("Update-Prüfung läuft bereits.");
        try
        {
            pending = null;
            using var client = createClient();
            using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(25));
            using var response = await client.GetAsync(FeedFor(installedVersion), HttpCompletionOption.ResponseHeadersRead, timeout.Token);
            if (response.StatusCode == HttpStatusCode.NoContent)
                return Unavailable("Für dieses System ist keine neuere Ausgabe verfügbar.");
            if (response.StatusCode == HttpStatusCode.NotFound)
            {
                var body = await ReadBody(response.Content, 16000, timeout.Token);
                try
                {
                    using var error = JsonDocument.Parse(body);
                    if (error.RootElement.ValueKind == JsonValueKind.Object
                        && Api.S(error.RootElement, "error") == "Kein passendes Tauri-Release gefunden.")
                        return Unavailable("Auf kico-dev.de ist für dieses System noch kein stabiles Update-Paket veröffentlicht.");
                }
                catch (JsonException) { }
                throw new InvalidDataException("Der Update-Endpunkt auf kico-dev.de ist nicht erreichbar (HTTP 404).");
            }
            using var doc = JsonDocument.Parse(await Read(response, 262144, timeout.Token, "das Update-Angebot"));
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
                throw new InvalidDataException("Der Update-Dienst hat ein ungültiges Angebot geliefert.");
            var version = Api.S(root, "version");
            if (!Version.TryParse(version, out var next) || next.Build < 0 || version != next.ToString(3))
                throw new InvalidDataException("Das Update-Angebot enthält eine ungültige Versionsnummer.");
            if (next <= Version.Parse(installedVersion))
                throw new InvalidDataException("Die angebotene Ausgabe ist nicht neuer als die installierte Version.");
            var fileStem = $"IT-Organizer-Pro-{version}-{Os}-{Arch}";
            var expected = $"{DownloadOrigin}/{AppId}/{version}/{fileStem}";
            var url = Api.S(root, "url");
            if (url != expected + ".zip" && (Os != "linux" || url != expected + ".tar.gz"))
                throw new InvalidDataException("Die Downloadadresse passt nicht zum erwarteten nativen Paket.");
            var digest = ReleaseSignature(Api.S(root, "signature"), version, publicKey);
            using var metadata = JsonDocument.Parse(await Get(client, Latest, 262144, timeout.Token, "die Paketdaten"));
            var artifact = metadata.RootElement;
            if (artifact.ValueKind != JsonValueKind.Object
                || !artifact.TryGetProperty("schemaVersion", out var schema)
                || schema.ValueKind != JsonValueKind.Number || !schema.TryGetInt32(out var schemaVersion) || schemaVersion != 1
                || Api.S(artifact, "appId") != AppId || Api.S(artifact, "channel") != "stable"
                || Api.S(artifact, "platform") != Os || Api.S(artifact, "arch") != Arch
                || Api.S(artifact, "version") != version || Api.S(artifact, "url") != url)
                throw new InvalidDataException("Die Katalogdaten stimmen nicht mit dem angebotenen Update-Paket überein.");
            var sha256 = Api.S(artifact, "sha256");
            if (sha256.Length != 64 || !sha256.All(char.IsAsciiHexDigit)
                || !artifact.TryGetProperty("size", out var size) || size.ValueKind != JsonValueKind.Number
                || !size.TryGetInt32(out var length) || length is <= 0 or > 536870912)
                throw new InvalidDataException("Größe oder Prüfsumme des Update-Pakets ist ungültig.");
            pending = new(version, url, sha256, length, digest);
            return new
            {
                available = true,
                fileName = Path.GetFileName(new Uri(url).AbsolutePath),
                version,
                notes = Api.S(root, "notes"),
                current = installedVersion,
            };
        }
        finally
        {
            gate.Release();
        }
    }

    async Task<byte[]> VerifiedBytes(Package release)
    {
        using var client = createClient();
        using var timeout = new CancellationTokenSource(TimeSpan.FromMinutes(5));
        var bytes = await Get(
            client,
            release.Url,
            release.Size,
            timeout.Token,
            "das Update-Paket"
        );
        if (
            bytes.LongLength != release.Size
            || !Convert
                .ToHexString(SHA256.HashData(bytes))
                .Equals(release.Sha256, StringComparison.OrdinalIgnoreCase)
        )
            throw new InvalidDataException(
                "Update wurde verändert oder unvollständig geladen."
            );
        VerifyContent(bytes, release.Digest);
        return bytes;
    }

    // Both the in-app worker and the one-time 1.1.1 launcher authenticate the public offer
    // and its bytes here, in the same process that extracts and installs the package.
    internal static async Task InstallFromChannel(string frontendPath, string from, string to,
        string? selectedHash, Func<Task> closeOldApp)
    {
        if (!OperatingSystem.IsWindows()) throw new PlatformNotSupportedException();
        WindowsUpdateInstaller.CheckVersion(frontendPath, from);
        var channel = new Updates(null, Client, PublicKey, from);
        await channel.Check();
        var offer = channel.pending;
        if (offer == null || offer.Version != to || (selectedHash != null
            && !selectedHash.Equals(offer.Sha256, StringComparison.OrdinalIgnoreCase)))
            throw new InvalidOperationException("Das ausgewählte Update wird im stabilen Kanal nicht mehr angeboten. Bitte die aktuelle Version auf kico-dev.de prüfen.");
        var bytes = await channel.VerifiedBytes(offer);
        await WindowsUpdateInstaller.Install(frontendPath, bytes, from, to, closeOldApp);
    }

    internal static Task InstallTransition(string frontendPath, Func<Task> closeOldApp) =>
        InstallFromChannel(frontendPath, "1.1.1", "1.1.2", null, closeOldApp);

    public async Task<object> Install(int frontendPid)
    {
        if (!await gate.WaitAsync(0)) throw new InvalidOperationException("Update-Vorgang läuft bereits.");
        try
        {
            var offer = pending ?? throw new InvalidOperationException("Zuerst nach Updates suchen.");
            var generation = workspace!.Generation;
            await WindowsUpdateInstaller.StartWorker(frontendPid, offer.Version, offer.Sha256, workspace.DirectoryPath,
                () => workspace.Unlocked && workspace.Generation == generation);
            pending = null;
            return new { installing = true, version = offer.Version };
        }
        finally { gate.Release(); }
    }

    public async Task<object> Download(string path)
    {
        if (!await gate.WaitAsync(0))
            throw new InvalidOperationException("Update-Vorgang läuft bereits.");
        try
        {
            var release =
                pending ?? throw new InvalidOperationException("Zuerst nach Updates suchen.");
            var generation = workspace!.Generation;
            var bytes = await VerifiedBytes(release);
            if (!workspace.Unlocked || workspace.Generation != generation)
                throw new InvalidOperationException("APP_LOCKED");
            CryptoStore.WriteAtomic(path, bytes);
            if (
                !OperatingSystem.IsWindows()
                && !path.EndsWith(".tar.gz", StringComparison.OrdinalIgnoreCase)
            )
                CryptoStore.Private(path);
            return new
            {
                path,
                verified = true,
                version = release.Version,
                message = "Paketgröße, Prüfsumme und Herausgebersignatur wurden geprüft. App schließen und heruntergeladenes Paket installieren.",
            };
        }
        finally
        {
            gate.Release();
        }
    }
}
