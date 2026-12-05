"""Loopback tests for the user SSH console, embedded RFB viewer and private-key export."""
import argparse, base64, concurrent.futures, hashlib, io, json, os, pathlib, queue, socket, struct, subprocess, sys, tempfile, threading, time
import paramiko
from cryptography.hazmat.primitives.ciphers import Cipher, modes
from cryptography.hazmat.decrepit.ciphers.algorithms import TripleDES
parser = argparse.ArgumentParser(description=__doc__)
physical = parser.add_mutually_exclusive_group()
physical.add_argument('--desktop-lock', action='store_true',
                    help='Use a real OS session lock with live SSH/VNC. Run only in a disposable desktop session and sign back in when prompted.')
physical.add_argument('--standby', action='store_true',
                      help='Wait for a real Linux or macOS sleep/wake cycle with live SSH/VNC. Suspend the test machine after READY standby, then wake it and sign back in.')
options = parser.parse_args()
if options.standby and sys.platform not in ('linux', 'darwin'):
    parser.error('--standby needs Linux or macOS suspend-aware system clocks')
ROOT = pathlib.Path(__file__).resolve().parents[2]
BACKEND = pathlib.Path(os.environ.get('ITOP_TEST_BACKEND', ROOT/('native/backend/bin/Debug/net10.0/Organizer.Backend'+('.exe' if os.name=='nt' else ''))))
ENV = dict(os.environ)
if 'DOTNET_ROOT' not in ENV and (pathlib.Path.home()/'.local/share/it-organizer-dev/dotnet').is_dir():
    ENV['DOTNET_ROOT']=str(pathlib.Path.home()/'.local/share/it-organizer-dev/dotnet')
class Rpc:
    def __init__(self, directory):
        self.p = subprocess.Popen([str(BACKEND), '--data-dir', directory], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=ENV)
        self.serial = 0; self.pending = {}; self.guard = threading.Lock()
        threading.Thread(target=self.read, daemon=True).start()
    def read(self):
        for line in self.p.stdout:
            result = json.loads(line)
            if result.get('id') in self.pending: self.pending[result['id']].put(result)
    def request(self, method, args=None):
        with self.guard:
            self.serial += 1; ident = self.serial; q = queue.Queue(); self.pending[ident] = q
            self.p.stdin.write(json.dumps(dict(id=ident,method=method,args=args or {}))+'\n'); self.p.stdin.flush()
        try: return q.get(timeout=20)
        finally: self.pending.pop(ident, None)
    def call(self, method, args=None):
        r = self.request(method,args); assert r['ok'], r; return r['result']
    def close(self):
        self.p.stdin.close(); self.p.wait(timeout=10)
def exact(conn, n):
    result = b''
    while len(result) < n:
        chunk = conn.recv(n-len(result))
        if not chunk: raise EOFError()
        result += chunk
    return result
class Vnc:
    def __init__(self, auth=False, oversized=False, wait_for_operator=False):
        self.wait_for_operator = wait_for_operator
        self.auth=auth; self.oversized=oversized; self.inputs=[]; self.closed=threading.Event(); self.failure=None
        self.listener=socket.socket();self.listener.bind(('127.0.0.1',0));self.listener.listen(1);self.port=self.listener.getsockname()[1]
        threading.Thread(target=self.run,daemon=True).start()
    def run(self):
        try:
            conn,_=self.listener.accept()
            with conn:
                self.conn=conn
                conn.settimeout(15);conn.sendall(b'RFB 003.008\n');assert exact(conn,12)==b'RFB 003.008\n'
                conn.sendall(bytes([1,2 if self.auth else 1]));assert exact(conn,1)==bytes([2 if self.auth else 1])
                if self.auth:
                    challenge=bytes(range(16));conn.sendall(challenge)
                    key=bytes(int(f'{b:08b}'[::-1],2) for b in b'vnc-pass')
                    expected=Cipher(TripleDES(key*3),modes.ECB()).encryptor().update(challenge)
                    assert exact(conn,16)==expected, 'VNC DES challenge response'
                conn.sendall(b'\0'*4);assert exact(conn,1)==b'\1'
                width,height=(65535,65535) if self.oversized else (2,1)
                conn.sendall(struct.pack('>HH',width,height)+bytes(16)+struct.pack('>I',4)+b'Test')
                if self.oversized:
                    assert conn.recv(1)==b'';return
                assert exact(conn,20)[4:8]==bytes([32,24,0,1])
                assert exact(conn,8)==bytes([2,0,0,1,0,0,0,0]);assert exact(conn,10)[0]==3
                conn.sendall(bytes([0,0,0,1])+struct.pack('>HHHHi',0,0,2,1,0)+bytes([255,0,0,0,0,255,0,0]))
                if self.wait_for_operator:
                    conn.settimeout(None)  # Only closure by the client can finish the peer check.
                while True:
                    kind=exact(conn,1)[0]
                    if kind==3: exact(conn,9)
                    elif kind==5: self.inputs.append(('pointer',exact(conn,5)))
                    elif kind==4: self.inputs.append(('key',exact(conn,7)))
                    else: raise AssertionError(kind)
        except EOFError: pass
        except Exception as error: self.failure=error
        finally: self.closed.set();self.listener.close()
forward_targets={}; pty_sizes=[]; allowed=None; hostkey=paramiko.RSAKey.generate(2048); ssh_closed=threading.Event(); stall_pty=False; pty_waiting=threading.Event(); pty_release=threading.Event()
class Shell(paramiko.ServerInterface):
    def check_auth_publickey(self,user,key): return paramiko.AUTH_SUCCESSFUL if user=='deploy' and key.get_base64()==allowed else paramiko.AUTH_FAILED
    def get_allowed_auths(self,user):return 'publickey'
    def check_channel_request(self,kind,chanid):return paramiko.OPEN_SUCCEEDED
    def check_channel_direct_tcpip_request(self,chanid,origin,destination):
        forward_targets[chanid]=destination
        return paramiko.OPEN_SUCCEEDED
    def check_channel_window_change_request(self,channel,width,height,*args):
        pty_sizes.append((width,height));return True
    def check_channel_pty_request(self,channel,term,width,height,*args):
        assert term==b'xterm-256color';pty_sizes.append((width,height))
        if stall_pty:
            pty_waiting.set();pty_release.wait(5)
        return True
    def check_channel_shell_request(self,channel):
        def echo():
            try:
                channel.send(b'console-ready\n')
                while data:=channel.recv(8192):
                    if data==b'exit\n':channel.send(b'farewell\n');channel.close();break
                    channel.send(b'received:'+data)
            finally:ssh_closed.set()
        threading.Thread(target=echo,daemon=True).start();return True
listener=socket.socket();listener.bind(('127.0.0.1',0));listener.listen();ssh_port=listener.getsockname()[1]
def ssh_serve():
    while True:
        try:conn,_=listener.accept()
        except OSError:return
        def handle(conn):
            transport=paramiko.Transport(conn);transport.add_server_key(hostkey)
            try:
                transport.start_server(server=Shell())
                while transport.is_active():
                    channel=transport.accept(.05)
                    if channel is not None and channel.chanid in forward_targets:
                        destination=forward_targets.pop(channel.chanid)
                        target=socket.create_connection(destination,timeout=5)
                        def pump(source,destination):
                            try:
                                while data:=source.recv(8192):destination.sendall(data)
                            except (OSError,EOFError):pass
                            finally:
                                try:destination.shutdown(1)
                                except (OSError,TypeError):pass
                                source.close()
                        threading.Thread(target=pump,args=(channel,target),daemon=True).start()
                        threading.Thread(target=pump,args=(target,channel),daemon=True).start()
            except Exception:pass
            finally:transport.close()
        threading.Thread(target=handle,args=(conn,),daemon=True).start()
threading.Thread(target=ssh_serve,daemon=True).start()
def until(callback):
    for _ in range(100):
        result=callback()
        if result:return result
        time.sleep(.03)
    raise AssertionError('Timed out')

def create_test_vault(rpc):
    deadline = time.monotonic() + 20
    if options.desktop_lock or options.standby:
        required = ('systemConnected',) if sys.platform == 'linux' and options.standby else ('sessionConnected', 'systemConnected')
        while True:
            watcher = rpc.call('status')['systemLock']
            if all(watcher[key] for key in required):
                break
            if time.monotonic() >= deadline:
                raise RuntimeError(f'System event observer did not become ready: {watcher}')
            time.sleep(.15)
    while True:
        reply = rpc.request('unlock', dict(password='remote-test-passphrase', create=True))
        if reply['ok']:
            return
        if ('Der Sperrstatus der Sitzung wird ermittelt.' not in reply.get('error', '')
                or time.monotonic() >= deadline):
            raise RuntimeError(reply.get('error', 'Vault creation failed'))
        time.sleep(.15)

def wait_desktop(rpc, locked):
    deadline = time.monotonic() + 120
    while time.monotonic() < deadline:
        status = rpc.call('status')
        if status['systemLock']['desktopLocked'] == locked:
            assert not status['workspace']['unlocked'], 'System session change reopened the workspace'
            return
        time.sleep(.15)
    raise AssertionError('Timed out waiting for the desktop to ' + ('lock' if locked else 'unlock'))

def sleep_clocks():
    """Read seconds since boot, including sleep and excluding sleep respectively."""
    if sys.platform == 'linux':
        return (lambda: time.clock_gettime(time.CLOCK_BOOTTIME),
                lambda: time.clock_gettime(time.CLOCK_MONOTONIC))
    import ctypes
    class Timebase(ctypes.Structure):
        _fields_ = [('numer', ctypes.c_uint32), ('denom', ctypes.c_uint32)]
    system = ctypes.CDLL('/usr/lib/libSystem.B.dylib')
    timebase = Timebase()
    if system.mach_timebase_info(ctypes.byref(timebase)) or not timebase.denom:
        raise RuntimeError('Cannot read Mach timebase')
    system.mach_continuous_time.restype = ctypes.c_uint64
    system.mach_absolute_time.restype = ctypes.c_uint64
    seconds_per_tick = timebase.numer / timebase.denom / 1e9
    return (lambda: system.mach_continuous_time() * seconds_per_tick,
            lambda: system.mach_absolute_time() * seconds_per_tick)

def wait_for_sleep(rpc):
    continuous, awake = sleep_clocks()
    # Bracket each pair of reads conservatively. Process descheduling cannot
    # count as physical sleep, even if it occurs between the two clock reads.
    awake_then = awake()
    continuous_then = continuous()
    print('READY standby: suspend the test machine now, keep it asleep for at least five seconds, then wake it and sign in.', flush=True)
    while awake() - awake_then < 120:
        continuous_now = continuous()
        awake_now = awake()
        slept = (continuous_now - continuous_then) - (awake_now - awake_then)
        if slept >= 1:
            until(lambda: not rpc.call('status')['workspace']['unlocked'])
            return slept
        time.sleep(.1)
    raise AssertionError('No physical sleep/wake detected within 120 seconds of awake time')

with tempfile.TemporaryDirectory(prefix='itop-remote-') as directory:
    rpc=Rpc(directory)
    try:
        create_test_vault(rpc)
        sid=rpc.call('save-server',dict(server=dict(name='Loopback',host='127.0.0.1',port=ssh_port,user='deploy')))
        rpc.call('generate-key',dict(name='test',serverId=sid));snapshot=rpc.call('snapshot');key=snapshot['keys'][0];allowed=key['publicKey'].split()[1]
        assert not rpc.request('ssh-open',dict(id=sid))['ok'];print('PASS unconfirmed host rejected')
        scan=rpc.call('host-scan',dict(id=sid));fingerprint='SHA256:'+base64.b64encode(hashlib.sha256(hostkey.asbytes()).digest()).decode().rstrip('=')
        assert scan['fingerprint']==fingerprint
        rpc.call('host-confirm',dict(scanId=scan['scanId'],fingerprint=fingerprint,confirmed=True))
        opened=rpc.call('ssh-open',dict(id=sid));until(lambda:'console-ready' in rpc.call('ssh-io')['output'])
        result=rpc.call('ssh-io',dict(input='hello\n'))
        if 'received:hello' not in result['output']:until(lambda:'received:hello' in rpc.call('ssh-io')['output'])
        print('PASS real SSH shell and interactive input')
        session=opened['sessionId']
        rpc.call('ssh-resize',dict(sessionId=session,columns=97,rows=31));until(lambda:(97,31) in pty_sizes)
        assert not rpc.request('ssh-io',dict(sessionId='stale',inputBase64='Yg=='))['ok']
        binary=b'\x1b[31m'+ 'Grüße €'.encode()
        rpc.call('ssh-io',dict(sessionId=session,inputBase64=base64.b64encode(binary).decode()))
        received=bytearray()
        def binary_echo():
            received.extend(base64.b64decode(rpc.call('ssh-io',dict(sessionId=session))['outputBase64']))
            return binary in received
        until(binary_echo)
        print('PASS xterm PTY, resize, byte-oriented UTF-8/escape IO and stale session rejection')
        credential=rpc.call('save-credential',dict(credential=dict(name='Stored VNC',serverId=sid,secret='vnc-pass')))
        target=rpc.call('save-server',dict(server=dict(name='Internal desktop',host='192.0.2.50',protocol='HTTPS')))
        remote_credential=rpc.call('save-credential',dict(credential=dict(name='Remote VNC',serverId=target,secret='vnc-pass')))
        for target_id,credential_id,gateway in [(sid,credential,''),(target,remote_credential,sid)]:
            tunneled=Vnc(auth=True)
            rpc.call('save-vnc-profile',dict(id=target_id,profile=dict(transport='ssh',host='127.0.0.1',port=tunneled.port,gatewayId=gateway,credentialId=credential_id)))
            connection=rpc.call('vnc-open',dict(id=target_id))
            until(lambda:rpc.call('vnc-io',dict(sessionId=connection['sessionId'])).get('width')==2)
            assert rpc.call('ssh-io',dict(sessionId=session))['connected']
            pointer_events = [dict(type='pointer', x=1, y=0, buttons=mask) for mask in [1, 0, 8, 0, 16, 0]]
            batch = dict(sessionId=connection['sessionId'], inputEvents=pointer_events)
            for invalid in (dict(batch, sessionId='stale'),
                            dict(batch, inputEvents=pointer_events * 43),
                            dict(batch, inputEvents=[pointer_events[0], dict(type='pointer', x=0, y=0)])):
                assert not rpc.request('vnc-io', invalid)['ok']
            assert rpc.call('vnc-io', batch)['connected']
            expected = [('pointer', struct.pack('>BHH', event['buttons'], 1, 0)) for event in pointer_events]
            until(lambda: len(tunneled.inputs) >= len(expected))
            assert tunneled.inputs == expected, 'tunneled click and wheel transitions must match the valid batch'
            ordered = [dict(type='key', code=0xffe3, down=True),
                       dict(type='pointer', x=0, y=0, buttons=1),
                       dict(type='pointer', x=0, y=0, buttons=0),
                       dict(type='key', code=0xffe3, down=False)]
            mixed_batch = dict(sessionId=connection['sessionId'], inputEvents=ordered)
            for invalid in (dict(mixed_batch, sessionId='stale'),
                            dict(mixed_batch, inputEvents=ordered * 65),
                            dict(mixed_batch, inputEvents=ordered + [dict(type='unknown')])):
                assert not rpc.request('vnc-io', invalid)['ok']
            assert rpc.call('vnc-io', mixed_batch)['connected']
            expected += [('key', struct.pack('>BxxI', 1, 0xffe3)),
                         ('pointer', struct.pack('>BHH', 1, 0, 0)),
                         ('pointer', struct.pack('>BHH', 0, 0, 0)),
                         ('key', struct.pack('>BxxI', 0, 0xffe3))]
            until(lambda: len(tunneled.inputs) >= len(expected))
            assert tunneled.inputs == expected, 'pointer and key transitions must preserve their joint order'
            if not gateway:
                rpc.call('save-vnc-profile',dict(id=target,profile=dict(transport='direct',host='127.0.0.1',port=5900,credentialId=remote_credential)))
                assert rpc.call('vnc-io',dict(sessionId=connection['sessionId']))['connected'], 'editing another server must retain active VNC'
            assert not rpc.request('vnc-io',dict(sessionId='stale'))['ok']
            rpc.call('remote-close',dict(kind='vnc',sessionId='stale'))
            assert rpc.call('vnc-io',dict(sessionId=connection['sessionId']))['connected']
            rpc.call('remote-close',dict(kind='vnc',sessionId=connection['sessionId']))
            assert tunneled.closed.wait(3) and tunneled.failure is None
            print('PASS stored VNC password through '+('separate gateway' if gateway else 'same-server SSH tunnel')+', independent SSH and session-scoped close')
        # Legacy direct tests below intentionally exercise a server without a saved profile.
        sid=rpc.call('save-server',dict(server=dict(name='Direct loopback',host='127.0.0.1',port=ssh_port,user='deploy',keyId=key['id'])))
        path=str(pathlib.Path(directory).parent/(pathlib.Path(directory).name+'-key'))
        try:
            assert not rpc.request('export-private-key',dict(id=key['id'],path=path,password='short'))['ok']
            rpc.call('export-private-key',dict(id=key['id'],path=path,password='export-key-passphrase'))
            exported=pathlib.Path(path).read_text();assert exported.startswith('-----BEGIN OPENSSH PRIVATE KEY-----')
            parsed=paramiko.Ed25519Key.from_private_key(io.StringIO(exported),password='export-key-passphrase');assert parsed.get_base64()==allowed
            assert os.name=='nt' or pathlib.Path(path).stat().st_mode & 0o777 == 0o600
            try:paramiko.Ed25519Key.from_private_key(io.StringIO(exported),password='wrong');raise AssertionError('password ignored')
            except paramiko.SSHException:pass
            print('PASS encrypted OpenSSH export, identity, wrong password, permissions')
        finally:pathlib.Path(path).unlink(missing_ok=True)
        for auth in [False,True]:
            vnc=Vnc(auth=auth,wait_for_operator=auth and (options.standby or options.desktop_lock))
            vnc_session=rpc.call('vnc-open',dict(id=sid,port=vnc.port,password='vnc-pass'))['sessionId']
            frame=until(lambda:(lambda r:r if r.get('frame')=='FF0000FF00FF00FF' else None)(rpc.call('vnc-io')))
            assert frame['width']==2 and frame['height']==1
            rpc.call('vnc-io',dict(x=1,y=0,buttons=1,keys=[dict(code=0xff0d,down=True),dict(code=0xff0d,down=False)]))
            until(lambda:len(vnc.inputs)==3)
            assert vnc.inputs[0]==('pointer',bytes([1,0,1,0,0]))
            rpc.call('vnc-io',dict(x=1,y=0,buttons=0,scroll=1))
            until(lambda:len(vnc.inputs)==6)
            assert vnc.inputs[-2]==('pointer',bytes([8,0,1,0,0]))
            assert vnc.inputs[-1]==('pointer',bytes([0,0,1,0,0]))
            if not auth:rpc.call('remote-close',dict(kind='vnc'))
            elif options.standby:
                status = rpc.call('status')
                assert status['workspace']['unlocked'] and status['systemLock']['systemConnected'], 'Power event observer is unavailable'
                assert rpc.call('ssh-io', dict(sessionId=session))['connected']
                assert rpc.call('vnc-io', dict(sessionId=vnc_session))['connected']
                assert not ssh_closed.is_set() and not vnc.closed.is_set()
                slept = wait_for_sleep(rpc)
            elif options.desktop_lock:
                watcher = rpc.call('status')['systemLock']
                assert watcher['sessionConnected'] and watcher['systemConnected'] and not watcher['desktopLocked']
                if os.name == 'nt':
                    import ctypes
                    assert ctypes.windll.user32.LockWorkStation(), 'Windows rejected the session lock'
                else:
                    print('Lock the test desktop now. Wait ten seconds before signing back in.', flush=True)
                wait_desktop(rpc, True)
                assert not rpc.request('unlock',dict(password='remote-test-passphrase'))['ok']
            else:rpc.call('lock')
            assert vnc.closed.wait(3);assert vnc.failure is None,vnc.failure
            print('PASS VNC '+('DES authentication and lock disconnect' if auth else 'frame, mouse, keys and explicit disconnect'))
        assert ssh_closed.wait(3);assert not rpc.request('ssh-io')['ok'];assert not rpc.request('vnc-io')['ok'];print('PASS lock ends SSH and denies remote IO')
        if options.standby or options.desktop_lock:
            print('Sign back in to the test desktop to continue.', flush=True)
            wait_desktop(rpc, False)
            assert not rpc.request('ssh-io', dict(sessionId=session))['ok']
            assert not rpc.request('vnc-io', dict(sessionId=vnc_session))['ok']
            assert not rpc.request('unlock', dict(password='incorrect-test-passphrase'))['ok']
        rpc.call('unlock',dict(password='remote-test-passphrase'))
        if options.standby or options.desktop_lock:
            assert rpc.call('status')['workspace']['unlocked']
            assert not rpc.request('ssh-io', dict(sessionId=session))['ok'], 'Previous SSH session survived reauthentication'
            assert not rpc.request('vnc-io', dict(sessionId=vnc_session))['ok'], 'Previous VNC session survived reauthentication'
            if options.standby:
                print(f'PASS physical sleep/wake, at least {slept:.2f}s suspended, both peers closed, stale SSH/VNC sessions denied, passphrase required', flush=True)
        vnc=Vnc(oversized=True);assert not rpc.request('vnc-open',dict(id=sid,port=vnc.port))['ok'];assert vnc.closed.wait(3);print('PASS oversized framebuffer rejected')
        rpc.call('ssh-open',dict(id=sid));until(lambda:'console-ready' in rpc.call('ssh-io')['output'])
        rpc.call('ssh-io',dict(input='exit\n'));until(lambda:rpc.call('ssh-io')['connected'] is False)
        for _ in range(12):
            opened=rpc.call('ssh-open',dict(id=sid));until(lambda:'console-ready' in rpc.call('ssh-io')['output'])
            with concurrent.futures.ThreadPoolExecutor() as pool:
                exited=pool.submit(rpc.request,'ssh-io',dict(input='exit\n'))
                resized=pool.submit(rpc.request,'ssh-resize',dict(sessionId=opened['sessionId'],columns=91,rows=27))
                replies=[exited.result(),resized.result()]
            assert all('disposed' not in reply.get('error','').lower() for reply in replies),replies
            until(lambda:rpc.call('ssh-io')['connected'] is False)
        print('PASS remote shell exit and concurrent resize close the session cleanly')
        stall_pty=True
        with concurrent.futures.ThreadPoolExecutor() as pool:
            task=pool.submit(rpc.request,'ssh-open',dict(id=sid))
            assert pty_waiting.wait(3)
            start=time.monotonic();rpc.call('lock');assert time.monotonic()-start<1.5
            pty_release.set();assert not task.result(10)['ok']
        print('PASS lock remains responsive during stalled SSH shell setup')
    finally:rpc.close();listener.close()
