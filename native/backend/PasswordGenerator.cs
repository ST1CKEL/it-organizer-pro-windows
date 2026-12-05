using System.Security.Cryptography;
using System.Text.Json;

namespace Organizer;

public static class PasswordGenerator
{
    public static string Generate(JsonElement args)
    {
        var vnc = Api.B(args, "vnc");
        var length =
            vnc ? 8
            : args.TryGetProperty("length", out var n) ? n.GetInt32()
            : 24;
        if (length is < 8 or > 256)
            throw new InvalidDataException("Passwortlänge: 8 bis 256 Zeichen verwenden.");
        var groups = new List<string>();
        bool Enabled(string name) =>
            !args.TryGetProperty(name, out var value) || value.ValueKind == JsonValueKind.True;
        if (vnc || Enabled("lower"))
            groups.Add("abcdefghijklmnopqrstuvwxyz");
        if (vnc || Enabled("upper"))
            groups.Add("ABCDEFGHIJKLMNOPQRSTUVWXYZ");
        if (vnc || Enabled("digits"))
            groups.Add("0123456789");
        if (!vnc && Enabled("symbols"))
            groups.Add("!#$%&()*+,-./:;<=>?@[]^_{|}~");
        if (groups.Count == 0)
            throw new InvalidDataException("Mindestens eine Zeichengruppe auswählen.");
        var alphabet = string.Concat(groups);
        var chars = new char[length];
        // Rejection sampling keeps every string satisfying the group constraints equally likely.
        do
        {
            for (var i = 0; i < chars.Length; i++)
                chars[i] = alphabet[RandomNumberGenerator.GetInt32(alphabet.Length)];
        } while (groups.Any(group => !chars.Any(group.Contains)));
        return new string(chars);
    }
}
