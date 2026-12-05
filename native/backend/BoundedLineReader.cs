using System.Text;

namespace Organizer;

// Keeps characters read ahead of a newline for the next request. Does not own the reader.
public sealed class BoundedLineReader(TextReader reader, int maximumCharacters) : IDisposable
{
    readonly char[] buffer = new char[8192];
    int position, available;
    bool failed;

    public async Task<string?> Read(CancellationToken token)
    {
        if (failed) throw new InvalidOperationException("Nachrichteneingang ist geschlossen.");
        var result = new StringBuilder();
        try
        {
            while (true)
            {
                token.ThrowIfCancellationRequested();
                if (position == available)
                {
                    position = 0;
                    available = await reader.ReadAsync(buffer.AsMemory(), token);
                    if (available == 0) return result.Length == 0 ? null : result.ToString();
                }
                var newline = Array.IndexOf(buffer, '\n', position, available - position);
                var end = newline >= 0 ? newline : available;
                var length = end - position;
                if (length > maximumCharacters - result.Length)
                    throw new InvalidDataException("Nachricht ist zu groß.");
                // JSON frames use LF or CRLF; a raw CR inside a frame remains
                // invalid JSON rather than silently changing the supplied data.
                result.Append(buffer, position, length);
                Array.Clear(buffer, position, length);
                position = end;
                if (newline >= 0)
                {
                    buffer[position++] = '\0';
                    if (result.Length > 0 && result[^1] == '\r') result.Length--;
                    return result.ToString();
                }
            }
        }
        catch { failed = true; Array.Clear(buffer); throw; }
        finally { result.Clear(); }
    }
    public void Dispose() { failed = true; Array.Clear(buffer); }
}
