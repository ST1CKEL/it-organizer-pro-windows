"""Sign the five programs in an existing Windows ZIP with a publisher-owned certificate."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import ssl
import subprocess
import sys
import tempfile
import zipfile


checks = runpy.run_path(str(Path(__file__).with_name('finish-signpath-windows.py')))


def certificate_pin(certificate, requested):
    fingerprint = requested.replace(':', '').lower()
    if not re.fullmatch(r'[0-9a-f]{64}', fingerprint):
        raise ValueError('Expected a SHA-256 certificate fingerprint in hexadecimal')
    der = ssl.PEM_cert_to_DER_cert(certificate.read_text(encoding='ascii').strip())
    if fingerprint != hashlib.sha256(der).hexdigest():
        raise ValueError('The public certificate does not match the requested SHA-256 fingerprint')
    return fingerprint


def timestamp_roots(explicit, stage):
    if explicit:
        if not explicit.is_file():
            raise ValueError('The TSA CA bundle is missing')
        return explicit
    for candidate in (ssl.get_default_verify_paths().cafile,
                      '/etc/ssl/certs/ca-certificates.crt',
                      '/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem'):
        if candidate and Path(candidate).is_file():
            return Path(candidate)
    roots = ssl.create_default_context().get_ca_certs(binary_form=True)
    if not roots:
        raise ValueError('Specify a trusted timestamp CA bundle with --tsa-ca-file')
    bundle = stage / 'tsa-roots.pem'
    bundle.write_text(''.join(ssl.DER_cert_to_PEM_cert(der) for der in roots), encoding='ascii')
    return bundle


def verify_signature(tool, signed, certificate, fingerprint, roots):
    report = subprocess.run(
        [tool, 'verify', '-in', signed, '-CAfile', certificate, '-TSA-CAfile', roots,
         '-require-leaf-hash', 'sha256:' + fingerprint],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors='replace'
    )
    # osslsigncode can verify a currently valid signer after a failed or absent timestamp.
    # Require its separate, successful verification of the signed timestamp as well.
    if report.returncode or 'Timestamp Server Signature verification: ok' not in report.stdout.splitlines():
        raise ValueError(f'Authenticode or RFC 3161 timestamp verification failed for {signed.name}\n{report.stdout}')


def password_input(path):
    if str(path) == '-':
        # osslsigncode reads up to 4095 bytes per invocation. Keep one bounded copy
        # for the five private stdin pipes, including the optional line ending.
        password = sys.stdin.buffer.read(4096)
        if len(password) > 4095 or not password.rstrip(b'\r\n') or b'\x00' in password:
            raise ValueError('Expected a non-empty signing password of at most 4095 bytes on stdin')
        return {'input': password}
    inherited_fd = re.fullmatch(r'/(?:proc/self|dev)/fd/([0-9]+)', str(path))
    return {'pass_fds': (int(inherited_fd.group(1)),)} if inherited_fd else {}


def sign_release(args):
    if args.output.exists():
        raise FileExistsError(f'The output already exists: {args.output}')
    fingerprint = certificate_pin(args.certificate, args.fingerprint)
    subprocess_options = password_input(args.pass_file)
    args.output.parent.mkdir(exist_ok=True, parents=True)
    with zipfile.ZipFile(args.unsigned) as original, tempfile.TemporaryDirectory(dir=args.output.parent) as tmp:
        checks['inventory'](original)
        status = checks['build_status'](original)
        stage = Path(tmp)
        roots = timestamp_roots(args.tsa_ca_file, stage)
        status['publisherSignature'] = 'Authenticode, self-signed publisher certificate, RFC 3161 timestamped'
        status['publisherCertificateSha256'] = fingerprint
        result = stage / 'release.zip'
        with zipfile.ZipFile(result, 'x') as finished:
            for entry in original.infolist():
                data = original.read(entry)
                if entry.filename in checks['EXECUTABLES']:
                    unsigned = stage / 'input.exe'
                    signed = stage / Path(entry.filename).name
                    unsigned.write_bytes(data)
                    subprocess.run(
                        [args.osslsigncode, 'sign', '-pkcs12', args.pkcs12, '-readpass', args.pass_file,
                         '-h', 'sha256', '-ts', args.timestamp_url, '-in', unsigned, '-out', signed],
                        check=True, **subprocess_options
                    )
                    signed_data = signed.read_bytes()
                    checks['verify_same_program'](entry.filename, data, signed_data)
                    verify_signature(args.osslsigncode, signed, args.certificate, fingerprint, roots)
                    data = signed_data
                elif entry.filename == checks['STATUS']:
                    data = (json.dumps(status, indent=2) + '\n').encode()
                finished.writestr(entry, data)
            finished.comment = original.comment
        os.link(result, args.output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('unsigned', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--pkcs12', type=Path, required=True, help='Encrypted publisher signing certificate and key')
    parser.add_argument('--pass-file', type=Path, required=True,
                        help='Private password file, inherited /proc/self/fd/N or "-" to read once from stdin')
    parser.add_argument('--certificate', type=Path, required=True, help='Public publisher certificate in PEM format')
    parser.add_argument('--fingerprint', required=True, help='Expected SHA-256 fingerprint of the DER certificate')
    parser.add_argument('--timestamp-url', required=True, help='RFC 3161 timestamp service URL')
    parser.add_argument('--tsa-ca-file', type=Path, help='Trusted timestamp CA bundle (defaults to system roots)')
    parser.add_argument('--osslsigncode', default='osslsigncode')
    args = parser.parse_args()
    try:
        sign_release(args)
    except (OSError, ValueError, zipfile.BadZipFile, subprocess.CalledProcessError) as error:
        parser.exit(1, f'{error}\n')
    print(args.output)


if __name__ == '__main__':
    main()
