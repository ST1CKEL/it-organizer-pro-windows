using System.Diagnostics;
using System.Security.Cryptography;
using System.Text.Json;

namespace Organizer.Team;

public sealed record TeamIdentity(string Recipient, string Identity)
{
    public override string ToString() => $"TeamIdentity {{ Recipient = {Recipient} }}";
}

/// <summary>The packaged Rust helper uses the existing age implementation. No secret process arguments.</summary>
public sealed class AgeCrypto(string executable)
{
    const int MaxOutput = 56_000_000;
    public async Task<TeamIdentity> Identity(CancellationToken cancel = default)
    {
        var result = await Invoke(new { operation = "identity" }, cancel);
        try { return JsonSerializer.Deserialize<TeamIdentity>(result, TeamJson.Options)
                ?? throw new InvalidOperationException("Verschlüsselungsantwort ist ungültig."); }
        finally { CryptographicOperations.ZeroMemory(result); }
    }
    public async Task<byte[]> Encrypt(string[] recipients, byte[] plaintext, CancellationToken cancel = default)
    {
        if (plaintext.Length > 40_000_000) throw new ArgumentException("Gemeinsamer Datenbestand ist zu groß.");
        return await Bytes(new { operation = "encrypt", recipients, plaintext = Convert.ToBase64String(plaintext) }, "ciphertext", cancel);
    }
    public Task<byte[]> Decrypt(string identity, byte[] ciphertext, CancellationToken cancel = default)
    {
        if (ciphertext.Length > 41_000_000) throw new ArgumentException("Verschlüsselter Datenbestand ist zu groß.");
        return Bytes(new { operation = "decrypt", identity, ciphertext = Convert.ToBase64String(ciphertext) }, "plaintext", cancel);
    }

    async Task<byte[]> Bytes(object request, string property, CancellationToken cancel)
    {
        var result = await Invoke(request, cancel);
        try
        {
            using var document = JsonDocument.Parse(result);
            return document.RootElement.GetProperty(property).GetBytesFromBase64();
        }
        catch (Exception exception) when (exception is JsonException or FormatException or KeyNotFoundException)
        { throw new InvalidOperationException("Verschlüsselungsantwort ist ungültig."); }
        finally { CryptographicOperations.ZeroMemory(result); }
    }
    async Task<byte[]> Invoke(object request, CancellationToken cancel)
    {
        cancel.ThrowIfCancellationRequested();
        if (!Path.IsPathFullyQualified(executable) || !File.Exists(executable))
            throw new InvalidOperationException("Der mitgelieferte Verschlüsselungshelfer fehlt.");
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(cancel);
        timeout.CancelAfter(TimeSpan.FromSeconds(20));
        using var process = new Process
        {
            StartInfo = new ProcessStartInfo(executable)
            {
                UseShellExecute = false, CreateNoWindow = true,
                RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true,
            },
        };
        var input = JsonSerializer.SerializeToUtf8Bytes(request, TeamJson.Options);
        Task<byte[]>? read = null;
        Task<byte[]>? errors = null;
        bool transferred = false;
        void Kill()
        {
            try { if (!process.HasExited) process.Kill(true); }
            catch (InvalidOperationException) { }
            catch (System.ComponentModel.Win32Exception) { }
        }
        try
        {
            if (!process.Start()) throw new InvalidOperationException("Verschlüsselungshelfer konnte nicht gestartet werden.");
            using var registration = timeout.Token.Register(Kill);
            var write = Write();
            read = Read(process.StandardOutput.BaseStream, MaxOutput, timeout.Token);
            errors = Read(process.StandardError.BaseStream, 4096, timeout.Token);
            await Task.WhenAll(write, read, errors, process.WaitForExitAsync(timeout.Token));
            if (process.ExitCode != 0) throw new InvalidOperationException("Verschlüsselung fehlgeschlagen: Identität, Freigabe und Datenbestand prüfen.");
            transferred = true;
            return await read;

            async Task Write()
            {
                try { await process.StandardInput.BaseStream.WriteAsync(input, timeout.Token); }
                finally { process.StandardInput.Close(); }
            }
        }
        catch (Exception) when (timeout.IsCancellationRequested)
        { throw new OperationCanceledException("Verschlüsselung abgebrochen oder Zeitlimit erreicht.", cancel.IsCancellationRequested ? cancel : timeout.Token); }
        finally
        {
            Kill();
            CryptographicOperations.ZeroMemory(input);
            if (!transferred && read is { IsCompletedSuccessfully: true }) CryptographicOperations.ZeroMemory(read.Result);
            if (errors is { IsCompletedSuccessfully: true }) CryptographicOperations.ZeroMemory(errors.Result);
        }
    }
    static async Task<byte[]> Read(Stream stream, int limit, CancellationToken cancel)
    {
        using var output = new MemoryStream();
        var bytes = new byte[65536];
        try
        {
            int count;
            while ((count = await stream.ReadAsync(bytes, cancel)) > 0)
            {
                if (output.Length + count > limit) throw new IOException("Verschlüsselungsantwort überschreitet das Größenlimit.");
                output.Write(bytes, 0, count);
            }
            return output.ToArray();
        }
        finally
        {
            CryptographicOperations.ZeroMemory(bytes);
            CryptographicOperations.ZeroMemory(output.GetBuffer());
        }
    }
}
