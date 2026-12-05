using System.Buffers.Binary;
using System.Security.Cryptography;
using System.Text;
using Org.BouncyCastle.Crypto.Parameters;
using Org.BouncyCastle.Security;
using Renci.SshNet;

namespace Organizer;

public static class Keys
{
    public static KeyRecord Public(string text, string name)
    {
        var p = text.Trim().Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries);
        if (
            p.Length < 2
            || !new[]
            {
                "ssh-ed25519",
                "ssh-rsa",
                "ecdsa-sha2-nistp256",
                "ecdsa-sha2-nistp384",
                "ecdsa-sha2-nistp521",
            }.Contains(p[0])
        )
            throw new InvalidDataException("Öffentlicher SSH-Schlüssel ist ungültig.");
        var blob = Convert.FromBase64String(p[1]);
        if (blob.Length < 12 || blob.Length > 32768)
            throw new InvalidDataException("Ungültiger SSH-Schlüssel.");
        var n = BinaryPrimitives.ReadInt32BigEndian(blob);
        if (n < 0 || n > blob.Length - 4 || Encoding.ASCII.GetString(blob, 4, n) != p[0])
            throw new InvalidDataException("Schlüsseltyp passt nicht zum Inhalt.");
        int offset = 4 + n;
        byte[] ReadField()
        {
            if (offset + 4 > blob.Length)
                throw new InvalidDataException("SSH-Schlüsselfeld fehlt.");
            int size = BinaryPrimitives.ReadInt32BigEndian(blob.AsSpan(offset));
            offset += 4;
            if (size < 1 || size > blob.Length - offset)
                throw new InvalidDataException("SSH-Schlüsselfeld ist beschädigt.");
            var field = blob.AsSpan(offset, size).ToArray();
            offset += size;
            return field;
        }
        if (p[0] == "ssh-ed25519")
        {
            if (ReadField().Length != 32)
                throw new InvalidDataException("Ed25519-Schlüssel muss 32 Byte enthalten.");
        }
        else if (p[0] == "ssh-rsa")
        {
            var exponent = ReadField();
            var modulus = ReadField();
            if (exponent.Length > 8 || modulus.Length < 128 || modulus.Length > 2049)
                throw new InvalidDataException("Ungültige RSA-Schlüsselgröße.");
        }
        else
        {
            var curve = Encoding.ASCII.GetString(ReadField());
            var point = ReadField();
            var expected = p[0][11..];
            int length = expected switch
            {
                "nistp256" => 65,
                "nistp384" => 97,
                "nistp521" => 133,
                _ => 0,
            };
            if (curve != expected || point.Length != length || point[0] != 4)
                throw new InvalidDataException("Ungültiger ECDSA-Schlüssel.");
        }
        if (offset != blob.Length)
            throw new InvalidDataException("Unerwartete Daten im SSH-Schlüssel.");
        return new()
        {
            Name = name,
            Type = p[0],
            PublicKey = p[0] + " " + p[1],
            Fingerprint = "SHA256:" + Convert.ToBase64String(SHA256.HashData(blob)).TrimEnd('='),
        };
    }

    public static KeyRecord Parse(string pem, string password, string name)
    {
        using var stream = new MemoryStream(Encoding.UTF8.GetBytes(pem));
        using var key = new PrivateKeyFile(stream, password);
        var blob = key.HostKeyAlgorithms.First().Data;
        var type = Encoding.ASCII.GetString(blob, 4, BinaryPrimitives.ReadInt32BigEndian(blob));
        return Public(type + " " + Convert.ToBase64String(blob), name);
    }

    public static async Task<byte[]> ExportOpenSsh(KeyMaterial material, string password)
    {
        Validation.Password(password);
        var exe = Path.Combine(
            AppContext.BaseDirectory,
            OperatingSystem.IsWindows() ? "itop-key-export.exe" : "itop-key-export"
        );
        using var process =
            System.Diagnostics.Process.Start(
                new System.Diagnostics.ProcessStartInfo(exe)
                {
                    RedirectStandardInput = true,
                    RedirectStandardOutput = true,
                    RedirectStandardError = true,
                    UseShellExecute = false,
                    CreateNoWindow = true,
                }
            ) ?? throw new IOException("Schlüsselexport-Modul fehlt.");
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(30));
        try
        {
            var output = Protocol.ReadBounded(process.StandardOutput, 65536, timeout.Token);
            var errors = Protocol.ReadBounded(process.StandardError, 4096, timeout.Token);
            await process.StandardInput.WriteAsync(
                Json.Write(
                    new
                    {
                        pem = material.Pem,
                        oldPassword = material.Passphrase,
                        password,
                    }
                )
            );
            process.StandardInput.Close();
            await process.WaitForExitAsync(timeout.Token);
            if (process.ExitCode != 0)
                throw new InvalidDataException(await errors);
            var pem = await output;
            if (
                Parse(pem, password, "").Fingerprint
                != Parse(material.Pem, material.Passphrase, "").Fingerprint
            )
                throw new InvalidDataException(
                    "Exportierter Schlüssel stimmt nicht mit dem Original überein."
                );
            return Encoding.UTF8.GetBytes(pem);
        }
        finally
        {
            if (!process.HasExited)
                process.Kill(true);
        }
    }

    static void U32(Stream s, uint n)
    {
        Span<byte> b = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32BigEndian(b, n);
        s.Write(b);
    }

    static void Field(Stream s, byte[] b)
    {
        U32(s, (uint)b.Length);
        s.Write(b);
    }

    static void Field(Stream s, string b) => Field(s, Encoding.UTF8.GetBytes(b));

    public static (KeyRecord, KeyMaterial) Generate(string name)
    {
        var secret = new Ed25519PrivateKeyParameters(new SecureRandom());
        var seed = secret.GetEncoded();
        var pub = secret.GeneratePublicKey().GetEncoded();
        using var publicBlob = new MemoryStream();
        Field(publicBlob, "ssh-ed25519");
        Field(publicBlob, pub);
        using var privateBlob = new MemoryStream();
        var check = RandomNumberGenerator.GetBytes(4);
        privateBlob.Write(check);
        privateBlob.Write(check);
        Field(privateBlob, "ssh-ed25519");
        Field(privateBlob, pub);
        Field(privateBlob, [.. seed, .. pub]);
        Field(privateBlob, name);
        byte padding = 1;
        while (privateBlob.Length % 8 != 0)
            privateBlob.WriteByte(padding++);
        using var file = new MemoryStream();
        file.Write(Encoding.ASCII.GetBytes("openssh-key-v1\0"));
        Field(file, "none");
        Field(file, "none");
        Field(file, Array.Empty<byte>());
        U32(file, 1);
        Field(file, publicBlob.ToArray());
        Field(file, privateBlob.ToArray());
        var encoded = Convert.ToBase64String(file.ToArray());
        var pem =
            "-----BEGIN OPENSSH PRIVATE KEY-----\n"
            + string.Join('\n', encoded.Chunk(70).Select(c => new string(c)))
            + "\n-----END OPENSSH PRIVATE KEY-----\n";
        CryptographicOperations.ZeroMemory(seed);
        return (Parse(pem, "", name), new(pem, ""));
    }
}
