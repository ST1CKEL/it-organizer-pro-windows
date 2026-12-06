"""Real loopback SSH/MCP tests. Uses artificial keys and a temporary workspace."""
import concurrent.futures, hashlib, json, os, pathlib, queue, socket, subprocess, tempfile, threading, time
import paramiko
ROOT = pathlib.Path(__file__).resolve().parents[2]
DOTNET = pathlib.Path.home()/'.local/share/it-organizer-dev/dotnet'
BACKEND = pathlib.Path(os.environ.get('ITOP_TEST_BACKEND',ROOT/('native/backend/bin/Debug/net10.0/Organizer.Backend'+('.exe' if os.name=='nt' else ''))))
env = dict(os.environ)
if DOTNET.is_dir():env.setdefault('DOTNET_ROOT',str(DOTNET))
count = 0
def check(value, name):
    global count
    assert value, name
    count += 1
    print('PASS', name, flush=True)
class Rpc:
    def __init__(self, args):
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=env)
        self.notifications = []; self.pending = {}; self.serial = 0; self.guard = threading.Lock()
        threading.Thread(target=self.read, daemon=True).start()
    def read(self):
        for line in self.p.stdout:
            try:
                obj=json.loads(line)
                if 'notification' in obj: self.notifications.append(obj['notification'])
                if obj.get('id') in self.pending: self.pending[obj['id']].put(obj)
            except Exception: pass
    def request(self, method, args={}, mcp=False, timeout=15):
        with self.guard:
            self.serial += 1; ident=self.serial; q=queue.Queue();self.pending[ident]=q
            obj={'jsonrpc':'2.0','id':ident,'method':method,'params':args} if mcp else {'id':ident,'method':method,'args':args}
            self.p.stdin.write(json.dumps(obj)+'\n');self.p.stdin.flush()
        result=q.get(timeout=timeout)
        self.pending.pop(ident,None)
        return result
    def call(self, method, args={}):
        r=self.request(method,args)
        assert r['ok'], r
        return r['result']
    def close(self):
        self.p.stdin.close()
        try: self.p.wait(timeout=5)
        except subprocess.TimeoutExpired: self.p.kill();self.p.wait()
commands=[]; allowed=None
hold_response=threading.Event(); resume_response=threading.Event(); response_started=threading.Event()
class SSH(paramiko.ServerInterface):
    def check_auth_publickey(self, username, key): return paramiko.AUTH_SUCCESSFUL if username=='deploy' and key.get_base64()==allowed else paramiko.AUTH_FAILED
    def get_allowed_auths(self, username): return 'publickey'
    def check_channel_request(self, kind, chanid): return paramiko.OPEN_SUCCEEDED if kind=='session' else paramiko.OPEN_FAILED_ADMINISTRATIVELY_PROHIBITED
    def check_channel_exec_request(self, channel, command):
        commands.append(command.decode())
        def respond():
            if hold_response.is_set():
                response_started.set()
                if not resume_response.wait(6): return
            time.sleep(.1);channel.send(b'loopback-ssh-output\n');channel.send_exit_status(0);channel.shutdown_write();channel.close()
        threading.Thread(target=respond,daemon=True).start(); return True
listener=socket.socket();listener.bind(('127.0.0.1',0));listener.listen();port=listener.getsockname()[1]
hostkey=paramiko.RSAKey.generate(2048)
def serve():
    while True:
        try: conn,_=listener.accept()
        except OSError:return
        def handle(conn):
            t=paramiko.Transport(conn);t.add_server_key(hostkey)
            try:
                t.start_server(server=SSH())
                while t.is_active(): time.sleep(.02)
            except Exception: pass
            finally:t.close()
        threading.Thread(target=handle,args=(conn,),daemon=True).start()
threading.Thread(target=serve,daemon=True).start()
with tempfile.TemporaryDirectory(prefix='itop-network-') as directory:
    rpc=Rpc([str(BACKEND),'--data-dir',directory])
    try:
        rpc.call('unlock',{'password':'network-master-passphrase','create':True})
        sid=rpc.call('save-server',{'server':{'name':'Loopback only','host':'127.0.0.1','port':port,'user':'deploy'}})
        rpc.call('generate-key',{'name':'Loopback test key','serverId':sid})
        snapshot=rpc.call('snapshot');allowed=snapshot['keys'][0]['publicKey'].split()[1]
        scan=rpc.call('host-scan',{'id':sid})
        import base64
        expected='SHA256:'+base64.b64encode(hashlib.sha256(hostkey.asbytes()).digest()).decode().rstrip('=')
        check(scan['fingerprint']==expected,'SSH host fingerprint derived from real handshake')
        check(not rpc.request('ssh-test',{'id':sid})['ok'],'unconfirmed SSH host denied')
        rpc.call('host-confirm',dict(scanId=scan['scanId'],fingerprint=expected,confirmed=True))
        result=rpc.call('ssh-test',{'id':sid});check(result['ok'] and commands[-1]=='true','real SSH public-key authentication and execution')
        grant=rpc.call('grant',{'serverId':sid,'label':'Loopback MCP test','minutes':1,'scopes':['diagnostics','write']})
        mcp=Rpc([str(BACKEND),'--mcp',grant['profile']])
        try:
            init=mcp.request('initialize',{'protocolVersion':'2025-06-18'},True)
            check(init['result']['serverInfo']['version'] == rpc.call('status')['workspace']['version'] == '1.1.1',
                  'MCP initialize via same-user named pipe reports the current native version')
            tools=mcp.request('tools/list',{},True)['result']['tools'];check({t['name'] for t in tools}=={'server_context','diagnostics','request_change'},'MCP advertises only granted scopes')
            context=mcp.request('tools/call',{'name':'server_context','arguments':{}},True);check('PRIVATE KEY' not in json.dumps(context),'MCP context does not leak private key material')
            rejected=mcp.request('tools/call',{'name':'git_status','arguments':{}},True);check('error' in rejected,'ungranted MCP tool denied')
            result=mcp.request('tools/call',{'name':'diagnostics','arguments':{}},True);check('loopback-ssh-output' in json.dumps(result),'MCP diagnostic executes through verified SSH')
            sibling=rpc.call('grant',{'serverId':sid,'label':'Second client','minutes':1,'scopes':['diagnostics']})
            with concurrent.futures.ThreadPoolExecutor() as pool:
                hold_response.set()
                try:
                    active=pool.submit(mcp.request,'tools/call',{'name':'diagnostics','arguments':{}},True)
                    assert response_started.wait(5), 'diagnostic did not start'
                    rpc.call('revoke',{'id':sibling['id']})
                finally:
                    hold_response.clear()
                    resume_response.set()
                check('loopback-ssh-output' in json.dumps(active.result(10)), 'revoking sibling grant preserves active diagnostic on same server')
            with concurrent.futures.ThreadPoolExecutor() as pool:
                future=pool.submit(mcp.request,'tools/call',{'name':'request_change','arguments':{'command':'echo individually-approved'}},True)
                deadline=time.time()+5;pending=[]
                while time.time()<deadline:
                    pending=rpc.call('status')['broker']['pending']
                    if pending:break
                    time.sleep(.05)
                check(pending and 'echo individually-approved' not in commands,'write waits for explicit individual confirmation')
                rpc.call('approve',{'id':pending[0]['id'],'allow':True})
                result=future.result(10);check('echo individually-approved' in commands and 'result' in result,'approved exact command executes once')
                check(not rpc.request('approve',{'id':pending[0]['id'],'allow':True})['ok'],'approval cannot be reused')
            rpc.call('lock');check('locked' in rpc.notifications,'backend immediately notifies frontend about lock');check(not pathlib.Path(grant['profile']).exists(),'lock removes MCP credential profile')
            check('error' in mcp.request('tools/list',{},True),'MCP fails closed after app lock')
        finally:mcp.close()
        rpc.call('unlock',{'password':'network-master-passphrase'})
        slow=socket.socket();slow.bind(('127.0.0.1',0));slow.listen()
        sid2=rpc.call('save-server',{'server':{'name':'Stalled handshake','host':'127.0.0.1','port':slow.getsockname()[1]}})
        with concurrent.futures.ThreadPoolExecutor() as pool:
            task=pool.submit(rpc.request,'host-scan',{'id':sid2})
            conn,_=slow.accept();start=time.monotonic();rpc.call('lock')
            check(time.monotonic()-start<2,'lock responds while SSH handshake is stalled')
            conn.close();slow.close();task.result(15)
        rpc.call('unlock',{'password':'network-master-passphrase'});check(len(rpc.call('snapshot')['servers'])==2,'concurrent network operation preserves encrypted data')
    finally:rpc.close()
listener.close()
print(f'{count} SSH/MCP integration checks passed.')
