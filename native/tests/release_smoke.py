"""Exercise the self-contained Linux package without DOTNET_ROOT or an installed runtime."""
import argparse, json, os, pathlib, subprocess, sys, tempfile
root=pathlib.Path(__file__).resolve().parents[2]
parser=argparse.ArgumentParser()
parser.add_argument('legacy_fixture',nargs='?')
parser.add_argument('--platform',default='linux')
args=parser.parse_args()
if args.platform.startswith('macos'):
    backend=root/'native/output'/args.platform/'IT-Organizer Pro.app/Contents/MacOS/Organizer.Backend'
elif args.platform.startswith('windows'):
    backend=root/'native/output'/args.platform/'IT-Organizer-Pro/Organizer.Backend.exe'
else:backend=root/'native/output'/args.platform/'IT-Organizer-Pro/Organizer.Backend'
env=dict(os.environ);env.pop('DOTNET_ROOT',None);env['DOTNET_MULTILEVEL_LOOKUP']='0'
with tempfile.TemporaryDirectory(prefix='itop-package-test-') as temp:
    p=subprocess.Popen([str(backend),'--data-dir',temp+'/workspace'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,env=env)
    serial=0
    def call(method,args={}):
        global serial
        serial+=1;p.stdin.write(json.dumps(dict(id=serial,method=method,args=args))+'\n');p.stdin.flush()
        while True:
            line=p.stdout.readline();assert line,'Packaged backend exited unexpectedly'
            result=json.loads(line)
            if result.get('id')==serial:break
        assert result['ok'],result
        return result['result']
    try:
        assert call('status')['workspace']['exists'] is False
        call('unlock',dict(password='packaged-test-passphrase',create=True))
        team=call('team-prepare')
        assert len(team['id'])==32 and team['recipient'].startswith('age1')
        assert call('snapshot')['context']['profiles'][0]['id']==team['id']
        sid=call('save-server',dict(server=dict(name='Package smoke test',host='192.0.2.1')))
        call('generate-key',dict(name='Package key',serverId=sid))
        backup=temp+'/portable.itbackup';call('backup',dict(path=backup,password='portable-backup-password'))
        assert call('preview-backup',dict(path=backup,password='portable-backup-password'))['privateKeys']==1
        assert 'PRIVATE KEY' not in pathlib.Path(backup).read_text()
        call('lock');call('unlock',dict(password='packaged-test-passphrase'))
        assert len(call('snapshot')['servers'])==1
        assert call('snapshot')['context']['profiles'][0]['id']==team['id']
        if args.legacy_fixture:
            preview=call('preview-backup',dict(path=str(pathlib.Path(args.legacy_fixture).resolve()),password='fixture-backup-passphrase'))
            assert [s['name'] for s in preview['servers']]==['Git-Migration']
            call('restore-backup',dict(id=preview['id'],password='migrated-test-passphrase',confirmed=True))
            call('unlock',dict(password='migrated-test-passphrase'))
            remotes=[r['remote'] for r in call('snapshot')['servers'][0]['repositories']]
            assert remotes==['ssh://git.example/ops/app.git','git.example:ops/app.git','ssh://git@git.example/ops/app.git']
        call('lock')
    finally:
        p.stdin.close()
        try:p.wait(timeout=5)
        except subprocess.TimeoutExpired:p.kill();p.wait()
    assert p.returncode==0,p.stderr.read()
print('PASS self-contained release: startup, encrypted team identity/helper, keys, backup, lock/reopen, clean shutdown'
      + ('; legacy fixture imported' if args.legacy_fixture else '; no legacy fixture supplied'))
