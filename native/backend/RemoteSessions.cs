using System.Buffers.Binary;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using Org.BouncyCastle.Crypto.Engines;
using Org.BouncyCastle.Crypto.Parameters;
using Renci.SshNet;

namespace Organizer;

// User connections have no relationship to MCP grants or its command permissions.
public sealed class RemoteSessions(Workspace workspace) : IDisposable
{
    readonly object gate = new();
    SshClient? ssh,
        tunnel;
    ShellStream? shell;

    ForwardedPortLocal? forward;
    VncSession? vnc;
    Server? sshTarget,
        vncTarget,
        gatewayTarget;
    string sshSession = "",
        vncSession = "";
    int sshGeneration,
        vncGeneration;
    long sshAttempt,
        vncAttempt;
    readonly Dictionary<string, CancellationTokenSource> pending = [];

    static bool SameTarget(WorkspaceData d, Server server) =>
        d.Servers.Any(s =>
            s.Id == server.Id
            && !s.Archived
            && s.Host == server.Host
            && s.Port == server.Port
            && s.User == server.User
            && s.KeyId == server.KeyId
            && s.Protocol == server.Protocol
        )
        && d.Keys.Any(k => k.Id == server.KeyId && !k.Archived)
        && d.PrivateKeys.ContainsKey(server.KeyId);

    static (SshClient Client, PrivateKeyFile Key) Client(WorkspaceData d, Server server)
    {
        Validation.Target(server, true);
        if (server.Archived || server.Protocol != "SSH")
            throw new InvalidOperationException("Aktiven SSH-Server auswählen.");
        var key =
            d.Keys.SingleOrDefault(k => k.Id == server.KeyId && !k.Archived)
            ?? throw new InvalidOperationException("Aktiven privaten SSH-Schlüssel zuordnen.");
        if (!d.PrivateKeys.TryGetValue(key.Id, out var material))
            throw new InvalidOperationException("Privaten Schlüssel zuerst importieren.");
        var pin =
            d.HostPins.SingleOrDefault(p => p.Host == server.Host && p.Port == server.Port)
            ?? throw new InvalidOperationException(
                "Hostschlüssel zuerst unter Zugang prüfen und bestätigen."
            );
        using var bytes = new MemoryStream(Encoding.UTF8.GetBytes(material.Pem));
        var privateKey = new PrivateKeyFile(bytes, material.Passphrase);
        var client = new SshClient(server.Host, server.Port, server.User, privateKey);
        client.ConnectionInfo.Timeout = TimeSpan.FromSeconds(10);
        client.HostKeyReceived += (_, e) =>
            e.CanTrust = pin.Fingerprint == "SHA256:" + e.FingerPrintSHA256;
        return (client, privateKey);
    }

    (CancellationTokenSource Stop, long Attempt) Begin(string kind)
    {
        lock (gate)
        {
            if (pending.Remove(kind, out var old))
                old.Cancel();
            var stop = new CancellationTokenSource(TimeSpan.FromSeconds(12));
            pending[kind] = stop;
            return (stop, kind == "ssh" ? ++sshAttempt : ++vncAttempt);
        }
    }

    void End(string kind, CancellationTokenSource stop)
    {
        lock (gate)
        {
            if (pending.GetValueOrDefault(kind) == stop)
                pending.Remove(kind);
        }
        stop.Dispose();
    }

    static void Session(JsonElement args, string expected)
    {
        if (args.TryGetProperty("sessionId", out var id) && id.GetString() != expected)
            throw new InvalidOperationException("Veraltete Verbindung. Erneut verbinden.");
    }

    public async Task<object> OpenSsh(string id, int columns = 120, int rows = 36)
    {
        await workspace.VerifyTeamAccess();
        Size(columns, rows);
        var state = workspace.Read(d => (Data: Json.Clone(d), Generation: workspace.Generation));
        var server = state.Data.Servers.Single(s => s.Id == id);
        var (client, privateKey) = Client(state.Data, server);
        using var keyOwnership = privateKey;
        var (stop, attempt) = Begin("ssh");
        ShellStream? opened = null;
        using var cancel = stop.Token.Register(client.Dispose);
        try
        {
            await client.ConnectAsync(stop.Token);
            opened = client.CreateShellStream(
                "xterm-256color",
                (uint)columns,
                (uint)rows,
                0,
                0,
                65536
            );
            return workspace.Read<object>(d =>
            {
                lock (gate)
                {
                    stop.Token.ThrowIfCancellationRequested();
                    if (workspace.Generation != state.Generation || attempt != sshAttempt)
                        throw new InvalidOperationException("APP_LOCKED");
                    if (!SameTarget(d, server))
                        throw new InvalidOperationException(
                            "Serverzugang wurde geändert. Erneut verbinden."
                        );
                    shell?.Dispose();
                    ssh?.Dispose();
                    ssh = client;
                    shell = opened;
                    sshTarget = server;
                    sshGeneration = state.Generation;
                    sshSession = Guid.NewGuid().ToString("N");
                    return new
                    {
                        connected = true,
                        serverId = id,
                        sessionId = sshSession,
                    };
                }
            });
        }
        catch
        {
            opened?.Dispose();
            client.Dispose();
            throw;
        }
        finally
        {
            End("ssh", stop);
        }
    }

    static void Size(int columns, int rows)
    {
        if (columns is < 2 or > 500 || rows is < 2 or > 300)
            throw new InvalidDataException("Ungültige Terminalgröße.");
    }

    public object Resize(JsonElement a) =>
        workspace.Read<object>(d =>
        {
            lock (gate)
            {
                Session(a, sshSession);
                RequireSsh(d);
                int columns = a.GetProperty("columns").GetInt32(),
                    rows = a.GetProperty("rows").GetInt32();
                Size(columns, rows);
                if (shell?.CanWrite != true)
                    return false;
                try
                {
                    shell.ChangeWindowSize((uint)columns, (uint)rows, 0, 0);
                    return true;
                }
                catch (ObjectDisposedException)
                {
                    // The peer can close the channel between CanWrite and the resize.
                    return false;
                }
            }
        });

    void RequireSsh(WorkspaceData d)
    {
        if (sshGeneration != workspace.Generation || sshTarget is null || !SameTarget(d, sshTarget))
        {
            Close("ssh");
            throw new InvalidOperationException("SSH-Zugang ist nicht mehr verfügbar.");
        }
    }

    public object SshIo(JsonElement a) =>
        workspace.Read<object>(d =>
        {
            lock (gate)
            {
                Session(a, sshSession);
                if (shell is not null)
                    RequireSsh(d);
                var input = a.TryGetProperty("inputBase64", out var encoded)
                    ? Convert.FromBase64String(encoded.GetString() ?? "")
                    : Encoding.UTF8.GetBytes(Api.S(a, "input"));
                if (input.Length > 65536)
                    throw new InvalidDataException("Eingabe zu lang.");
                var buffer = new byte[65536];
                int used = 0;
                bool connected = false;
                try
                {
                    if (shell is not null && ssh?.IsConnected == true)
                    {
                        if (input.Length > 0 && shell.CanWrite)
                        {
                            shell.Write(input, 0, input.Length);
                            shell.Flush();
                        }
                        while (shell.DataAvailable && used < buffer.Length)
                        {
                            var count = shell.Read(buffer, used, buffer.Length - used);
                            if (count == 0)
                                break;
                            used += count;
                        }
                        connected = shell.CanWrite || shell.DataAvailable;
                    }
                }
                catch (ObjectDisposedException)
                {
                    // SSH.NET closes streams asynchronously on remote EOF. Keep bytes
                    // already read and report a normal end, including concurrent input.
                }
                var result = new
                {
                    connected,
                    output = Encoding.UTF8.GetString(buffer, 0, used),
                    outputBase64 = Convert.ToBase64String(buffer, 0, used),
                    serverId = sshTarget?.Id ?? "",
                    sessionId = sshSession,
                };
                if (!connected)
                    Close("ssh");
                return result;
            }
        });

    public async Task<object> OpenVnc(JsonElement a)
    {
        await workspace.VerifyTeamAccess();
        var state = workspace.Read(d => (Data: Json.Clone(d), Generation: workspace.Generation));
        var server = state.Data.Servers.Single(s => s.Id == Api.S(a, "id"));
        if (server.Archived)
            throw new InvalidOperationException("Aktiven Server auswählen.");
        // Legacy callers can still supply port/password; saved profiles are authoritative.
        var profile =
            server.Vnc
            ?? new VncProfile
            {
                Transport = "direct",
                Host = server.Host,
                Port = a.TryGetProperty("port", out var p) ? p.GetInt32() : 5900,
            };
        Validation.Target(new Server { Host = profile.Host, Port = profile.Port });
        var password = Api.S(a, "password");
        if (profile.CredentialId.Length > 0)
            password =
                state
                    .Data.Credentials.SingleOrDefault(c =>
                        c.Id == profile.CredentialId
                        && c.ServerId == server.Id
                        && c.Kind == "password"
                    )
                    ?.Secret
                ?? throw new InvalidOperationException("VNC-Passwort erneut zuordnen.");
        if (password.Length > 8 || password.Any(c => c > 255))
            throw new InvalidDataException(
                "Klassisches VNC verwendet höchstens acht Latin-1-Zeichen."
            );
        var connection = new VncSession();
        SshClient? sshTunnel = null;
        PrivateKeyFile? tunnelKey = null;
        ForwardedPortLocal? port = null;
        Server? gateway = null;
        var (stop, attempt) = Begin("vnc");
        using var cancelVnc = stop.Token.Register(connection.Dispose);
        CancellationTokenRegistration cancelTunnel = default;
        try
        {
            var host = profile.Host;
            var targetPort = profile.Port;
            if (profile.Transport == "ssh")
            {
                gateway =
                    state.Data.Servers.SingleOrDefault(s =>
                        s.Id == (profile.GatewayId.Length == 0 ? server.Id : profile.GatewayId)
                    ) ?? throw new InvalidOperationException("SSH-Gateway erneut auswählen.");
                (sshTunnel, tunnelKey) = Client(state.Data, gateway);
                cancelTunnel = stop.Token.Register(sshTunnel.Dispose);
                await sshTunnel.ConnectAsync(stop.Token);
                port = new ForwardedPortLocal("127.0.0.1", 0, profile.Host, (uint)profile.Port);
                sshTunnel.AddForwardedPort(port);
                port.Start();
                host = "127.0.0.1";
                targetPort = (int)port.BoundPort;
            }
            await connection.Connect(host, targetPort, password);
            return workspace.Read<object>(d =>
            {
                lock (gate)
                {
                    stop.Token.ThrowIfCancellationRequested();
                    if (workspace.Generation != state.Generation || attempt != vncAttempt)
                        throw new InvalidOperationException("APP_LOCKED");
                    var current = d.Servers.SingleOrDefault(s => s.Id == server.Id && !s.Archived);
                    if (
                        current is null
                        || Json.Write(current.Vnc) != Json.Write(server.Vnc)
                        || current.Host != server.Host
                        || gateway is not null && !SameTarget(d, gateway)
                    )
                        throw new InvalidOperationException(
                            "Verbindungsprofil wurde geändert. Erneut verbinden."
                        );
                    CloseVnc();
                    vnc = connection;
                    tunnel = sshTunnel;
                    forward = port;
                    gatewayTarget = gateway;
                    vncTarget = server;
                    vncGeneration = state.Generation;
                    vncSession = Guid.NewGuid().ToString("N");
                    return new
                    {
                        connected = true,
                        serverId = server.Id,
                        sessionId = vncSession,
                        transport = profile.Transport,
                    };
                }
            });
        }
        catch
        {
            connection.Dispose();
            port?.Dispose();
            sshTunnel?.Dispose();
            throw;
        }
        finally
        {
            cancelTunnel.Dispose();
            tunnelKey?.Dispose();
            End("vnc", stop);
        }
    }

    static Action<VncSession> VncInputEvent(JsonElement input)
    {
        switch (input.GetProperty("type").GetString())
        {
            case "pointer":
                int x = input.GetProperty("x").GetInt32(), y = input.GetProperty("y").GetInt32();
                byte buttons = input.GetProperty("buttons").GetByte();
                return session => session.Pointer(x, y, buttons);
            case "key":
                uint code = input.GetProperty("code").GetUInt32();
                bool down = input.GetProperty("down").GetBoolean();
                return session => session.Key(code, down);
            default:
                throw new InvalidDataException("Unbekanntes VNC-Eingabeereignis.");
        }
    }

    public object VncIo(JsonElement a) =>
        workspace.Read<object>(d =>
        {
            lock (gate)
            {
                Session(a, vncSession);
                if (vnc is null)
                    return new
                    {
                        connected = false,
                        serverId = vncTarget?.Id ?? "",
                        sessionId = vncSession,
                    };
                if (
                    vncGeneration != workspace.Generation
                    || !d.Servers.Any(s => s.Id == vncTarget!.Id && !s.Archived)
                    || gatewayTarget is not null
                        && (!SameTarget(d, gatewayTarget) || tunnel?.IsConnected != true)
                )
                {
                    Close("vnc");
                    throw new InvalidOperationException("VNC-Zugang ist nicht mehr verfügbar.");
                }
                if (a.TryGetProperty("inputEvents", out var events))
                {
                    if (events.GetArrayLength() > 256)
                        throw new InvalidDataException("Zu viele VNC-Eingabeereignisse.");
                    if (a.TryGetProperty("keys", out _) || a.TryGetProperty("x", out _)
                        || a.TryGetProperty("scroll", out _))
                        throw new InvalidDataException("VNC-Eingabeformate nicht mischen.");
                    // Validate the entire batch before forwarding its first press.
                    var inputs = events.EnumerateArray().Select(VncInputEvent).ToArray();
                    foreach (var send in inputs)
                        send(vnc);
                }
                if (a.TryGetProperty("x", out var x))
                    vnc.Pointer(
                        x.GetInt32(),
                        a.GetProperty("y").GetInt32(),
                        a.GetProperty("buttons").GetByte()
                    );
                if (a.TryGetProperty("scroll", out var scroll) && a.TryGetProperty("x", out var sx))
                {
                    int direction = scroll.GetInt32();
                    if (direction != 0)
                    {
                        int y = a.GetProperty("y").GetInt32();
                        byte buttons = a.GetProperty("buttons").GetByte();
                        vnc.Pointer(sx.GetInt32(), y, (byte)(buttons | (direction > 0 ? 8 : 16)));
                        vnc.Pointer(sx.GetInt32(), y, buttons);
                    }
                }
                if (a.TryGetProperty("keys", out var keys))
                {
                    if (keys.GetArrayLength() > 256)
                        throw new InvalidDataException("Zu viele Tastatureingaben.");
                    foreach (var key in keys.EnumerateArray())
                        vnc.Key(
                            key.GetProperty("code").GetUInt32(),
                            key.GetProperty("down").GetBoolean()
                        );
                }
                var snapshot = vnc.Snapshot(vncTarget!.Id, vncSession);
                if (!vnc.IsConnected)
                    CloseVnc();
                return snapshot;
            }
        });

    void CloseVnc()
    {
        vnc?.Dispose();
        vnc = null;
        forward?.Dispose();
        forward = null;
        tunnel?.Dispose();
        tunnel = null;
        vncTarget = null;
        gatewayTarget = null;
        vncSession = "";
    }

    public void ProfileChanged(string serverId)
    {
        lock (gate)
        {
            if (vncTarget?.Id == serverId)
                Close("vnc");
        }
    }

    public void Close(string kind, string? sessionId = null)
    {
        lock (gate)
        {
            if (sessionId is not null && sessionId != (kind == "ssh" ? sshSession : vncSession))
                return;
            if (pending.Remove(kind, out var stop))
                stop.Cancel();
            if (kind == "ssh")
            {
                ++sshAttempt;
                shell?.Dispose();
                shell = null;
                ssh?.Dispose();
                ssh = null;
                sshTarget = null;
                sshSession = "";
            }
            if (kind == "vnc")
            {
                ++vncAttempt;
                CloseVnc();
            }
        }
    }

    public void Dispose()
    {
        Close("ssh");
        Close("vnc");
    }
}

// RFB 3.8, raw encoding, true-colour pixels; bounded framebuffer and protocol reads.
public sealed class VncSession : IDisposable
{
    public bool IsConnected
    {
        get
        {
            lock (pixelsGate)
                return connected;
        }
    }
    readonly TcpClient client = new();
    readonly CancellationTokenSource stop = new();
    readonly object pixelsGate = new(),
        writeGate = new();
    NetworkStream stream = null!;
    byte[] pixels = [];
    int width,
        height;
    long revision,
        delivered = -1;
    string error = "";
    bool connected;

    async Task<byte[]> Read(int count)
    {
        if (count < 0 || count > 32_000_000)
            throw new IOException("VNC-Nachricht ist zu groß.");
        var bytes = new byte[count];
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(stop.Token);
        timeout.CancelAfter(TimeSpan.FromSeconds(15));
        await stream.ReadExactlyAsync(bytes, timeout.Token);
        return bytes;
    }

    static int U16(byte[] b, int offset = 0) =>
        BinaryPrimitives.ReadUInt16BigEndian(b.AsSpan(offset));

    async Task<int> U32() => checked((int)BinaryPrimitives.ReadUInt32BigEndian(await Read(4)));

    void Write(byte[] bytes)
    {
        lock (writeGate)
            stream.Write(bytes);
    }

    public async Task Connect(string host, int port, string password)
    {
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(12));
        await client.ConnectAsync(host, port, timeout.Token);
        stream = client.GetStream();
        var version = Encoding.ASCII.GetString(await Read(12));
        if (version is not "RFB 003.008\n" and not "RFB 003.007\n")
            throw new IOException("VNC benötigt RFB 3.7 oder 3.8.");
        Write(Encoding.ASCII.GetBytes(version));
        int count = (await Read(1))[0];
        if (count == 0)
            throw new IOException("VNC lehnt die Verbindung ab.");
        var types = await Read(count);
        byte security =
            types.Contains((byte)2) ? (byte)2
            : types.Contains((byte)1) ? (byte)1
            : throw new IOException(
                "VNC-Sicherheitsverfahren nicht unterstützt. RFB mit VNC-Passwort über VPN oder SSH-Tunnel verwenden."
            );
        Write([security]);
        if (security == 2)
        {
            var challenge = await Read(16);
            var key = new byte[8];
            var encoded = Encoding.Latin1.GetBytes(password);
            for (int i = 0; i < Math.Min(8, encoded.Length); i++)
            for (int bit = 0; bit < 8; bit++)
                key[i] |= (byte)(((encoded[i] >> bit) & 1) << (7 - bit));
            var des = new DesEngine();
            des.Init(true, new KeyParameter(key));
            var response = new byte[16];
            des.ProcessBlock(challenge, 0, response, 0);
            des.ProcessBlock(challenge, 8, response, 8);
            Write(response);
            Array.Clear(key);
            Array.Clear(encoded);
        }
        if ((security == 2 || version == "RFB 003.008\n") && await U32() != 0)
            throw new IOException("VNC-Anmeldung abgelehnt. Passwort prüfen.");
        Write([1]); // shared desktop
        var init = await Read(24);
        width = U16(init);
        height = U16(init, 2);
        if (width < 1 || height < 1 || width * (long)height > 4_000_000)
            throw new IOException("VNC-Auflösung überschreitet 4 Millionen Pixel.");
        var nameLength = checked((int)BinaryPrimitives.ReadUInt32BigEndian(init.AsSpan(20)));
        if (nameLength > 65536)
            throw new IOException("Ungültiger VNC-Desktopname.");
        await Read(nameLength);
        pixels = new byte[width * height * 4];
        // 32 bits, depth 24, little endian, RGB maxima 255 and shifts 0/8/16.
        Write([0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0]);
        Write([2, 0, 0, 1, 0, 0, 0, 0]); // raw encoding only
        connected = true;
        Request(false);
        _ = Task.Run(Receive);
    }

    void Request(bool incremental)
    {
        var b = new byte[10];
        b[0] = 3;
        b[1] = incremental ? (byte)1 : (byte)0;
        BinaryPrimitives.WriteUInt16BigEndian(b.AsSpan(6), (ushort)width);
        BinaryPrimitives.WriteUInt16BigEndian(b.AsSpan(8), (ushort)height);
        Write(b);
    }

    async Task Receive()
    {
        try
        {
            while (!stop.IsCancellationRequested)
            {
                // Waiting for an unchanged desktop must not trigger a read timeout.
                var typeBuffer = new byte[1];
                await stream.ReadExactlyAsync(typeBuffer, stop.Token);
                int type = typeBuffer[0];
                if (type == 0)
                {
                    var header = await Read(3);
                    int rectangles = U16(header, 1);
                    for (int i = 0; i < rectangles; i++)
                    {
                        var r = await Read(12);
                        int x = U16(r),
                            y = U16(r, 2),
                            w = U16(r, 4),
                            h = U16(r, 6);
                        if (
                            BinaryPrimitives.ReadInt32BigEndian(r.AsSpan(8)) != 0
                            || x + w > width
                            || y + h > height
                        )
                            throw new IOException("Nicht unterstütztes VNC-Bildformat.");
                        var raw = await Read(checked(w * h * 4));
                        lock (pixelsGate)
                        {
                            for (int row = 0; row < h; row++)
                                raw.AsSpan(row * w * 4, w * 4)
                                    .CopyTo(pixels.AsSpan(((y + row) * width + x) * 4));
                            for (int row = y; row < y + h; row++)
                            for (int col = x; col < x + w; col++)
                                pixels[(row * width + col) * 4 + 3] = 255;
                            revision++;
                        }
                    }
                    await Task.Delay(80, stop.Token);
                    Request(true);
                }
                else if (type == 2)
                { /* bell */
                }
                else if (type == 3)
                {
                    await Read(3);
                    int n = await U32();
                    if (n > 1_000_000)
                        throw new IOException("VNC-Zwischenablage zu groß.");
                    await Read(n);
                }
                else
                    throw new IOException("Nicht unterstützte VNC-Nachricht.");
            }
        }
        catch (Exception e)
        {
            if (!stop.IsCancellationRequested)
                error = e.Message;
        }
        finally
        {
            connected = false;
        }
    }

    public void Pointer(int x, int y, byte buttons)
    {
        if (!connected)
            return;
        var b = new byte[6];
        b[0] = 5;
        b[1] = buttons;
        BinaryPrimitives.WriteUInt16BigEndian(b.AsSpan(2), (ushort)Math.Clamp(x, 0, width - 1));
        BinaryPrimitives.WriteUInt16BigEndian(b.AsSpan(4), (ushort)Math.Clamp(y, 0, height - 1));
        Write(b);
    }

    public void Key(uint key, bool down)
    {
        if (!connected)
            return;
        var b = new byte[8];
        b[0] = 4;
        b[1] = down ? (byte)1 : (byte)0;
        BinaryPrimitives.WriteUInt32BigEndian(b.AsSpan(4), key);
        Write(b);
    }

    public object Snapshot(string serverId, string sessionId)
    {
        lock (pixelsGate)
        {
            string? frame = delivered == revision ? null : Convert.ToHexString(pixels);
            delivered = revision;
            return new
            {
                connected,
                serverId,
                sessionId,
                width,
                height,
                frame,
                error,
            };
        }
    }

    public void Dispose()
    {
        stop.Cancel();
        client.Dispose();
        connected = false;
    }
}
