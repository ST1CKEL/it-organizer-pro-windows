"""Verify the returned Windows binaries and record Authenticode status in the final ZIP."""
import argparse
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import zipfile


STATUS = 'windows-x64/build-status.json'
EXECUTABLES = {
    'windows-x64/IT-Organizer-Pro/' + name + '.exe' for name in (
        'IT-Organizer-Pro', 'Organizer.Backend', 'itop-legacy-import', 'itop-key-export', 'itop-team-crypto'
    )
}


def build_status(archive):
    status = json.loads(archive.read(STATUS))
    if (status.get('platform') != 'windows-x64' or status.get('publisherSignature') != 'unsigned'
            or not re.fullmatch(r'(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}', status.get('version', ''))):
        raise ValueError('Expected an unsigned Windows package with a three-part release version')
    return status


def inventory(archive):
    names = [entry.filename for entry in archive.infolist() if not entry.is_dir()]
    if len(set(names)) != len(names):
        raise ValueError('Duplicate ZIP entry')
    if {name for name in names if name.lower().endswith(('.exe', '.dll'))} != EXECUTABLES:
        raise ValueError('Expected exactly the five packaged Windows programs')
    return set(names)


def verify_same_program(name, original, signed):
    """These unsigned PE32+ candidates may change only in the fields used for signing."""
    if len(original) < 64 or original[:2] != b'MZ':
        raise ValueError(f'Invalid Windows program: {name}')
    pe_header = struct.unpack_from('<I', original, 0x3c)[0]
    optional_header = pe_header + 24
    checksum = optional_header + 64
    # The fifth PE32+ data directory holds a file offset and size for WIN_CERTIFICATE.
    cert_entry = optional_header + 112 + 4 * 8
    header_end = cert_entry + 8
    if (header_end > len(original) or header_end > len(signed)
            or original[pe_header:pe_header + 4] != b'PE\0\0'
            or struct.unpack_from('<H', original, optional_header)[0] != 0x20b
            or struct.unpack_from('<H', original, pe_header + 20)[0] < header_end - optional_header
            or struct.unpack_from('<I', original, optional_header + 108)[0] < 5
            or original[cert_entry:header_end] != bytes(8)):
        raise ValueError(f'Expected an unsigned PE32+ candidate: {name}')
    offset, size = struct.unpack_from('<II', signed, cert_entry)
    padding = -len(original) % 8
    if size == 0 or offset != len(original) + padding or offset + size != len(signed):
        raise ValueError(f'Missing or misplaced embedded certificate: {name}')
    before, after = memoryview(original), memoryview(signed)
    if (before[:checksum] != after[:checksum]
            or before[checksum + 4:cert_entry] != after[checksum + 4:cert_entry]
            or before[header_end:] != after[header_end:len(original)]
            or after[len(original):offset] != bytes(padding)):
        raise ValueError(f'The signed program differs from the original build: {name}')


def finalize(unsigned, returned, output):
    output.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(unsigned) as original, zipfile.ZipFile(returned) as signed:
        files = inventory(original)
        if inventory(signed) != files:
            raise ValueError('The signing service returned a different package inventory')
        status = build_status(original)
        with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
            stage = Path(tmp)
            for name in sorted(files):
                if name in EXECUTABLES:
                    binary = signed.read(name)
                    verify_same_program(name, original.read(name), binary)
                    (stage / Path(name).name).write_bytes(binary)
                elif original.read(name) != signed.read(name):
                    raise ValueError(f'The signing service changed {name}')
            verifier = Path(__file__).with_name('verify-signpath-windows.ps1')
            subprocess.run(['pwsh', '-NoProfile', '-NonInteractive', '-File', str(verifier), str(stage)], check=True)
            status['publisherSignature'] = 'Authenticode, SignPath Foundation, timestamped'
            result = stage / 'final.zip'
            with zipfile.ZipFile(result, 'x', zipfile.ZIP_DEFLATED) as final:
                for entry in original.infolist():
                    if entry.filename == STATUS:
                        data = (json.dumps(status, indent=2) + '\n').encode()
                    else:
                        data = signed.read(entry.filename) if entry.filename in EXECUTABLES else original.read(entry)
                    final.writestr(entry, data)
            # Make the complete, verified ZIP visible without replacing a previous result.
            os.link(result, output)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--version', action='store_true', help='Print the package version as a GitHub Actions output')
    parser.add_argument('unsigned', type=Path)
    parser.add_argument('returned', type=Path, nargs='?')
    parser.add_argument('output', type=Path, nargs='?')
    args = parser.parse_args()
    if args.version:
        if args.returned or args.output:
            parser.error('--version takes only the unsigned package path')
        with zipfile.ZipFile(args.unsigned) as archive:
            print('version=' + build_status(archive)['version'])
    else:
        if not (args.returned and args.output):
            parser.error('specify the unsigned, returned and final ZIP paths')
        finalize(args.unsigned, args.returned, args.output)
