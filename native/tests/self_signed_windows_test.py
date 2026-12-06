"""Check publisher pinning, required timestamps and atomic Windows release packaging."""

import argparse
import hashlib
import io
import json
from pathlib import Path
import runpy
import ssl
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile


HERE = Path(__file__).resolve().parent
signer = runpy.run_path(str(HERE.parent / 'scripts/sign-windows-release.py'))
example_pair = runpy.run_path(str(HERE / 'signpath_windows_test.py'))['example_pair']


class SelfSignedReleaseTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.payloads = {}
        self.args = argparse.Namespace(
            unsigned=root / 'unsigned.zip', output=root / 'finished.zip',
            certificate=root / 'public.pem', fingerprint=hashlib.sha256(b'fixture').hexdigest(),
            tsa_ca_file=root / 'tsa-roots.pem', timestamp_url='https://tsa.example.test/',
            pkcs12=root / 'private.p12', pass_file=root / 'password', osslsigncode='osslsigncode')
        self.args.certificate.write_text(ssl.DER_cert_to_PEM_cert(b'fixture'))
        self.args.tsa_ca_file.touch()
        with zipfile.ZipFile(self.args.unsigned, 'w') as archive:
            for name in sorted(signer['checks']['EXECUTABLES']):
                original, signed = example_pair(name.encode())
                archive.writestr(name, original)
                self.payloads[Path(name).name] = (bytes(original), bytes(signed))
            archive.writestr(signer['checks']['STATUS'], json.dumps(
                dict(version='1.1.0', platform='windows-x64', publisherSignature='unsigned')))
            archive.writestr('windows-x64/LICENSE', 'License fixture')
            archive.comment = b'archive fixture'

    def signing_command(self, command, **options):
        if command[1] == 'sign':
            self.assertEqual(command[command.index('-ts') + 1], self.args.timestamp_url)
            self.assertEqual(command[command.index('-readpass') + 1], self.args.pass_file)
            output = command[command.index('-out') + 1]
            original, signed = self.payloads[output.name]
            self.assertEqual(command[command.index('-in') + 1].read_bytes(), original)
            output.write_bytes(signed)
            return subprocess.CompletedProcess(command, 0)
        self.assertEqual(command[1], 'verify')
        self.assertEqual(command[command.index('-CAfile') + 1], self.args.certificate)
        self.assertEqual(command[command.index('-TSA-CAfile') + 1], self.args.tsa_ca_file)
        self.assertEqual(command[command.index('-require-leaf-hash') + 1], 'sha256:' + self.args.fingerprint)
        return subprocess.CompletedProcess(command, 0, stdout=self.report)

    def test_exact_package_and_no_overwrite(self):
        self.report = 'Timestamp Server Signature verification: ok\nSignature verification: ok\n'
        with patch.object(subprocess, 'run', side_effect=self.signing_command) as commands:
            signer['sign_release'](self.args)
            self.assertEqual(commands.call_count, 10)
            with self.assertRaises(FileExistsError):
                signer['sign_release'](self.args)
        with zipfile.ZipFile(self.args.output) as result, zipfile.ZipFile(self.args.unsigned) as original:
            self.assertEqual(result.namelist(), original.namelist())
            self.assertEqual(result.comment, original.comment)
            for name in signer['checks']['EXECUTABLES']:
                self.assertEqual(result.read(name), self.payloads[Path(name).name][1])
            self.assertEqual(result.read('windows-x64/LICENSE'), original.read('windows-x64/LICENSE'))
            status = json.loads(result.read(signer['checks']['STATUS']))
            self.assertEqual(status['publisherCertificateSha256'], self.args.fingerprint)
            self.assertIn('self-signed', status['publisherSignature'])

    def test_absent_or_invalid_timestamp_leaves_no_package(self):
        for self.report in ('Signature verification: ok', 'Timestamp Server Signature verification: failed'):
            with self.subTest(report=self.report), patch.object(subprocess, 'run', side_effect=self.signing_command):
                with self.assertRaisesRegex(ValueError, 'timestamp verification failed'):
                    signer['sign_release'](self.args)
                self.assertFalse(self.args.output.exists())

    def test_wrong_public_certificate_stops_before_signing(self):
        self.args.fingerprint = '0' * 64
        with patch.object(subprocess, 'run') as command:
            with self.assertRaisesRegex(ValueError, 'fingerprint'):
                signer['sign_release'](self.args)
            command.assert_not_called()
        self.assertFalse(self.args.output.exists())

    def test_password_on_stdin_is_forwarded_to_all_five_sign_commands_only(self):
        self.args.pass_file = Path('-')
        self.report = 'Timestamp Server Signature verification: ok'
        password = b'fixture password\n'
        source = argparse.Namespace(buffer=io.BytesIO(password))
        with patch.object(sys, 'stdin', source), patch.object(subprocess, 'run', side_effect=self.signing_command) as commands:
            signer['sign_release'](self.args)
        for call in commands.call_args_list:
            if call.args[0][1] == 'sign':
                self.assertEqual(call.kwargs['input'], password)
                self.assertNotIn(password.decode().strip(), call.args[0])
            else:
                self.assertNotIn('input', call.kwargs)

    def test_invalid_stdin_password_stops_before_signing(self):
        self.args.pass_file = Path('-')
        for password in (b'', b'\r\n', b'x' * 4096, b'x\x00y'):
            source = argparse.Namespace(buffer=io.BytesIO(password))
            with self.subTest(length=len(password)), patch.object(sys, 'stdin', source), patch.object(subprocess, 'run') as command:
                with self.assertRaisesRegex(ValueError, 'password'):
                    signer['sign_release'](self.args)
                command.assert_not_called()
                self.assertFalse(self.args.output.exists())


if __name__ == '__main__':
    unittest.main()
