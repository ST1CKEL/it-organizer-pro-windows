"""Catalog imports through real stdio MCP and same-user pipe; temporary vault only."""
import concurrent.futures
import copy
import json
import os
from pathlib import Path
import queue
import subprocess
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[2]
BACKEND = Path(os.environ.get('ITOP_TEST_BACKEND', ROOT / ('native/backend/bin/Debug/net10.0/Organizer.Backend'+('.exe' if os.name=='nt' else ''))))
ENV = dict(os.environ)
if 'DOTNET_ROOT' not in ENV:
    for candidate in [Path.home()/'.dotnet', Path.home()/'.local/share/it-organizer-dev/dotnet']:
        if (candidate/'dotnet').is_file():
            ENV['DOTNET_ROOT'] = str(candidate)
            break

class Rpc:
    def __init__(self, args):
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, text=True, env=ENV)
        self.waiters = {}; self.serial = 0; self.guard = threading.Lock()
        threading.Thread(target=self.read, daemon=True).start()
    def read(self):
        for line in self.p.stdout:
            response = json.loads(line)
            waiter = self.waiters.get(response.get('id'))
            if waiter: waiter.put(response)
    def request(self, method, args=None, mcp=False):
        with self.guard:
            self.serial += 1; ident = self.serial; waiter = queue.Queue()
            self.waiters[ident] = waiter
            request = dict(id=ident, method=method)
            request.update(dict(jsonrpc='2.0', params=args or {}) if mcp else dict(args=args or {}))
            self.p.stdin.write(json.dumps(request) + '\n'); self.p.stdin.flush()
        try: return waiter.get(timeout=15)
        finally: self.waiters.pop(ident, None)
    def call(self, method, args=None):
        result = self.request(method, args)
        assert result['ok'], result
        return result['result']
    def close(self):
        self.p.stdin.close()
        try: self.p.wait(timeout=5)
        except subprocess.TimeoutExpired: self.p.kill(); self.p.wait()
        self.p.stderr.close(); self.p.stdout.close()

count = 0
def check(condition, message):
    global count
    assert condition, message
    count += 1; print('PASS', message, flush=True)
def tool(mcp, name, args=None):
    return mcp.request('tools/call', dict(name=name, arguments=args or {}), True)
def content(response):
    assert 'result' in response, response
    return json.loads(response['result']['content'][0]['text'])
def preview(mcp, batch):
    return content(tool(mcp, 'catalog_preview_import', {'batch': batch}))['previewId']
def pending(rpc):
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        items = rpc.call('status')['broker']['pending']
        if items: return items[0]
        time.sleep(.02)
    raise AssertionError('No catalog approval displayed')
def apply(rpc, mcp, ident, allow=True, mutate=None):
    with concurrent.futures.ThreadPoolExecutor() as pool:
        task = pool.submit(tool, mcp, 'catalog_apply_import', {'previewId': ident})
        approval = pending(rpc)
        check(approval['kind'] == 'catalog', 'catalog approval distinguished from remote command')
        if mutate: mutate()
        rpc.call('approve', dict(id=approval['id'], allow=allow))
        return task.result(10)

def run():
    with tempfile.TemporaryDirectory(prefix='itop-catalog-mcp-') as directory:
        folder = Path(directory)
        subprocess.run(['ssh-keygen', '-q', '-t', 'ed25519', '-N', '', '-f', str(folder/'key')], check=True)
        public = (folder/'key.pub').read_text()
        rpc = Rpc([str(BACKEND), '--data-dir', str(folder/'vault')]); clients = []
        try:
            check(not rpc.request('grant-catalog', {'label':'test'})['ok'], 'locked catalog cannot grant MCP access')
            rpc.call('unlock', dict(password='catalog-test-master-passphrase', create=True))
            def grant():
                result = rpc.call('grant-catalog', dict(label='Catalog integration test', minutes=1))
                client = Rpc([str(BACKEND), '--mcp', result['profile']]); clients.append(client)
                return result, client
            g, mcp = grant()
            check(rpc.call('snapshot')['servers'] == [], 'catalog grant works without a server or SSH key')
            tools = mcp.request('tools/list', {}, True)['result']['tools']
            check({t['name'] for t in tools} == {'catalog_list','catalog_get_server','catalog_preview_import','catalog_apply_import'}, 'catalog tools exclude SSH commands and secret access')
            check('error' in tool(mcp,'diagnostics'), 'catalog grant cannot run remote diagnostics')
            check('error' in tool(mcp,'request_change', {'command':'true'}), 'catalog grant cannot request remote commands')
            check('error' in tool(mcp,'server_context'), 'catalog grant cannot impersonate a server grant')
            batch = dict(keys=[dict(id='inventory-key', name='Artificial test key', publicKey=public)],
                         servers=[dict(id='inventory-server',name='Artificial server',host='192.0.2.21',port=51122,user='root',keyId='inventory-key',notes=[dict(id='inventory-note', title='Inventory',text='Observed service metadata')])])
            ident = preview(mcp,batch)
            check(not rpc.call('snapshot')['servers'], 'preview does not persist servers or public keys')
            other_grant, other = grant()
            check('error' in tool(other,'catalog_apply_import',{'previewId':ident}), 'preview bound to its originating grant')
            rejected = apply(rpc,mcp,ident,False,mutate=lambda: rpc.call('revoke',{'id':other_grant['id']}))
            check('error' in rejected and not rpc.call('snapshot')['servers'], 'denial writes no imported data')
            check('error' in tool(mcp,'catalog_apply_import',{'previewId':ident}), 'denied preview cannot be replayed')
            ident = preview(mcp,batch)
            result = apply(rpc,mcp,ident)
            check(content(result)['saved'], 'approved import writes through the real MCP pipe')
            snapshot = rpc.call('snapshot'); server = snapshot['servers'][0]
            check(len(snapshot['servers']) == len(snapshot['keys']) == 1 and server['keyId'] == snapshot['keys'][0]['id'], 'server and public-key association imported atomically')
            check(not snapshot['privateKeyIds'], 'public-key import does not invent private key material')
            check('Artificial server' not in (folder/'vault/workspace.itvault').read_text(), 'MCP imports encrypted at rest')
            check('error' in tool(mcp,'catalog_apply_import',{'previewId':ident}), 'successful preview cannot be replayed')
            server['repositories']=[dict(id='existing-repo',name='Preserved repo',remote='git@example.com:team/repo.git',path='/srv/repo',branch='main',keyId='',account='git',notes='Preserve')]
            server['notes'].append(dict(id='manual-note',title='Manual note',text='Must remain',source='Manual',date='2026-01-01'))
            rpc.call('save-server',{'server':server})
            rpc.call('save-credential',{'credential':dict(name='Private marker',serverId=server['id'],secret='do-not-expose-token-marker')})
            repeat=copy.deepcopy(batch);repeat['keys'][0]['id']='same-fingerprint-other-id';repeat['servers'][0]['keyId']='same-fingerprint-other-id';repeat['servers'][0]['os']='Debian 13'
            content(apply(rpc,mcp,preview(mcp,repeat)))
            snap=rpc.call('snapshot'); saved=snap['servers'][0]
            check(len(snap['servers'])==len(snap['keys'])==1 and len(saved['notes'])==2, 'repeated import deduplicates server, fingerprint and note IDs')
            check(saved['repositories'][0]['id']=='existing-repo' and len(snap['credentials'])==1, 'import preserves repositories, manual notes and credentials')
            all_output=json.dumps(content(tool(mcp,'catalog_list')))+json.dumps(content(tool(mcp,'catalog_get_server',{'serverId':server['id']})))
            check('do-not-expose-token-marker' not in all_output and 'PRIVATE KEY' not in all_output, 'catalog read tools exclude stored secrets')
            unchanged=content(tool(mcp,'catalog_preview_import',{'batch':repeat}))
            check(not unchanged['changes']['servers'] and not unchanged['changes']['keys'], 'identical import produces no metadata changes')
            content(apply(rpc,mcp,unchanged['previewId']))
            before=rpc.call('snapshot')['servers'][0]
            ident=preview(mcp,dict(servers=[dict(id='inventory-server',name='Artificial server',host='192.0.2.21',os='Should not commit')]))
            result=apply(rpc,mcp,ident,mutate=lambda:rpc.call('favorite',{'id':server['id']}))
            check('error' in result and rpc.call('snapshot')['servers'][0]['os']==before['os'], 'concurrent catalog edit invalidates approved stale preview')
            bad=copy.deepcopy(batch);bad['privateKeys']={'secret':'forbidden'}
            check('error' in tool(mcp,'catalog_preview_import',{'batch':bad}), 'private-key fields rejected rather than silently accepted')
            bad=copy.deepcopy(batch);bad['keys'][0]['publicKey']='-----BEGIN OPENSSH PRIVATE KEY-----'
            check('error' in tool(mcp,'catalog_preview_import',{'batch':bad}), 'private material rejected in public-key field')
            bad=copy.deepcopy(batch);bad['servers'].append(dict(bad['servers'][0]))
            check('error' in tool(mcp,'catalog_preview_import',{'batch':bad}), 'duplicate incoming server IDs rejected')
            second=rpc.call('save-server',{'server':dict(name='Other server',host='192.0.2.22')})
            bad=dict(servers=[dict(id=server['id'],name='Other server',host='192.0.2.21')])
            check('error' in tool(mcp,'catalog_preview_import',{'batch':bad}), 'conflicting ID and name cannot overwrite another server')
            bad=dict(servers=[dict(id='another-id',name='Bad port',host='192.0.2.23',port=70000)])
            check('error' in tool(mcp,'catalog_preview_import',{'batch':bad}), 'invalid target rejected before any partial persistence')
            ident=preview(mcp,repeat)
            with concurrent.futures.ThreadPoolExecutor() as pool:
                task=pool.submit(tool,mcp,'catalog_apply_import',{'previewId':ident})
                pending(rpc);rpc.call('revoke',{'id':g['id']})
                check('error' in task.result(10), 'revocation cancels pending catalog approval')
            check('error' in tool(mcp,'catalog_list'), 'revoked grant cannot read catalog')
            g,mcp=grant();ident=preview(mcp,repeat)
            with concurrent.futures.ThreadPoolExecutor() as pool:
                task=pool.submit(tool,mcp,'catalog_apply_import',{'previewId':ident})
                pending(rpc);rpc.call('lock')
                check('error' in task.result(10), 'locking cancels pending import')
            check(not Path(g['profile']).exists(), 'locking removes catalog credential profile')
            rpc.call('unlock',dict(password='catalog-test-master-passphrase'))
            check(len(rpc.call('snapshot')['servers'])==2, 'imported data survives encrypted vault reload')
        finally:
            for client in clients: client.close()
            rpc.close()
    print(f'{count} catalog MCP checks passed.')

if __name__ == '__main__':
    run()
