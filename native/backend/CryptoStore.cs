using System.Security.Cryptography;
using System.Text;

namespace Organizer;

public sealed record Envelope(
    string Format,
    int Version,
    int Iterations,
    byte[] Salt,
    byte[] Nonce,
    byte[] Ciphertext,
    byte[] Tag
);

public static class CryptoStore
{
    public const int Iterations = 600000;
    public const string Format = "stickelbroeck-it-organizer-aes256gcm";
    public static readonly byte[] Context = Encoding.UTF8.GetBytes(Format + ":1");

    public static byte[] Derive(string passphrase, byte[] salt) =>
        Rfc2898DeriveBytes.Pbkdf2(passphrase, salt, Iterations, HashAlgorithmName.SHA256, 32);

    public static byte[] Encrypt(WorkspaceData data, byte[] key, byte[] salt) => EncryptObject(data, key, salt);

    public static byte[] EncryptStore(WorkspaceStore store, byte[] key, byte[] salt)
    {
        store.Check();
        return EncryptObject(store, key, salt);
    }

    static byte[] EncryptObject<T>(T data, byte[] key, byte[] salt)
    {
        var plain = System.Text.Json.JsonSerializer.SerializeToUtf8Bytes(data, Json.Options);
        var nonce = RandomNumberGenerator.GetBytes(12);
        var encrypted = new byte[plain.Length];
        var tag = new byte[16];
        try
        {
            if (plain.Length > 40_000_000)
                throw new InvalidDataException("Arbeitsbereich überschreitet 40 MB.");
            using var aes = new AesGcm(key, 16);
            aes.Encrypt(nonce, plain, encrypted, tag, Context);
            return Encoding.UTF8.GetBytes(
                Json.Write(new Envelope(Format, 1, Iterations, salt, nonce, encrypted, tag))
            );
        }
        finally
        {
            CryptographicOperations.ZeroMemory(plain);
        }
    }

    public static byte[] JsonSerializerBytes(WorkspaceData data) =>
        Encoding.UTF8.GetBytes(Json.Write(data));

    public static Envelope Read(string path)
    {
        SafePath(path);
        if (new FileInfo(path).Length is <= 0 or > 64_000_000)
            throw new InvalidDataException("Datei ist zu groß.");
        var e = Json.Read<Envelope>(File.ReadAllText(path));
        if (
            e.Format != Format
            || e.Version != 1
            || e.Iterations != Iterations
            || e.Salt is null
            || e.Nonce is null
            || e.Tag is null
            || e.Ciphertext is null
            || e.Salt.Length != 32
            || e.Nonce.Length != 12
            || e.Tag.Length != 16
            || e.Ciphertext.Length > 40_000_000
        )
            throw new InvalidDataException("Unbekanntes oder beschädigtes Sicherungsformat.");
        return e;
    }

    public static WorkspaceData Decrypt(Envelope e, byte[] key) => DecryptStore(e, key).Local;

    public static WorkspaceStore DecryptStore(Envelope e, byte[] key)
    {
        var plain = new byte[e.Ciphertext.Length];
        try
        {
            using var aes = new AesGcm(key, 16);
            aes.Decrypt(e.Nonce, e.Ciphertext, e.Tag, plain, Context);
            using var document = System.Text.Json.JsonDocument.Parse(plain);
            if (document.RootElement.TryGetProperty("version", out var version) && version.GetInt32() == 3)
            {
                var store = System.Text.Json.JsonSerializer.Deserialize<WorkspaceStore>(plain, Json.Options)
                    ?? throw new InvalidDataException("Lokaler Arbeitsbereichsspeicher fehlt.");
                store.Check();
                store.NativeV3 = true;
                return store;
            }
            var d = System.Text.Json.JsonSerializer.Deserialize<WorkspaceData>(plain, Json.Options)
                ?? throw new InvalidDataException("Arbeitsbereich fehlt.");
            if (d.Version == 1)
            {
                d.Version = 2;
                d.MigratedFromV1 = true;
            }
            Validation.Check(d);
            return new WorkspaceStore { Local = d };
        }
        catch (CryptographicException)
        {
            throw new InvalidDataException(
                "Passphrase stimmt nicht oder die Datei wurde verändert."
            );
        }
        finally
        {
            CryptographicOperations.ZeroMemory(plain);
        }
    }

    public static void SafePath(string path)
    {
        if (path.Split(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar).Contains(".."))
            throw new IOException("Dateipfade mit .. sind nicht erlaubt.");
        var full = Path.GetFullPath(path);
        // macOS provides these root-owned compatibility aliases itself.
        if (OperatingSystem.IsMacOS())
        {
            if (full.StartsWith("/var/"))
                full = "/private" + full;
            else if (full.StartsWith("/tmp/"))
                full = "/private" + full;
        }
        for (var part = full; !string.IsNullOrEmpty(part); part = Path.GetDirectoryName(part))
        {
            var info = new FileInfo(part);
            if (
                info.LinkTarget is not null
                || (info.Exists && (info.Attributes & FileAttributes.ReparsePoint) != 0)
            )
                throw new IOException("Symbolische Dateiverweise sind hier nicht erlaubt.");
        }
        if (File.Exists(full) && new FileInfo(full).Attributes.HasFlag(FileAttributes.Device))
            throw new IOException("Gerätedateien sind hier nicht erlaubt.");
    }

    public static void Private(string path, bool directory = false)
    {
        if (!OperatingSystem.IsWindows())
            File.SetUnixFileMode(
                path,
                directory
                    ? UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute
                    : UnixFileMode.UserRead | UnixFileMode.UserWrite
            );
    }

    public static void WriteAtomic(string path, byte[] bytes, bool previous = false)
    {
        path = Path.GetFullPath(path);
        SafePath(path);
        var dir = Path.GetDirectoryName(path)!;
        Directory.CreateDirectory(dir);
        var temp = Path.Combine(dir, ".itop-write-" + Guid.NewGuid().ToString("N"));
        try
        {
            using (
                var f = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None)
            )
            {
                Private(temp);
                f.Write(bytes);
                f.Flush(true);
            }
            if (previous && File.Exists(path))
            {
                WriteAtomic(path + ".previous", File.ReadAllBytes(path));
            }
            File.Move(temp, path, true);
            Private(path);
        }
        finally
        {
            if (File.Exists(temp))
                File.Delete(temp);
        }
    }

    public static void Export(WorkspaceData d, string path, string password)
    {
        Validation.Password(password);
        Validation.Check(d);
        var salt = RandomNumberGenerator.GetBytes(32);
        var key = Derive(password, salt);
        try
        {
            WriteAtomic(path, Encrypt(d, key, salt));
            _ = Decrypt(Read(path), key);
        }
        finally
        {
            CryptographicOperations.ZeroMemory(key);
        }
    }
}
