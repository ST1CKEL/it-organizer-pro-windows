"""Regression checks for binding the signed programs to the original build artifact."""
import runpy
import struct
import unittest
from pathlib import Path


script = Path(__file__).resolve().parents[1] / 'scripts' / 'finish-signpath-windows.py'
verify_same_program = runpy.run_path(str(script))['verify_same_program']


def example_pair(payload):
    pe_header = 0x80
    optional_header = pe_header + 24
    original = bytearray(optional_header + 240)
    original[:2] = b'MZ'
    struct.pack_into('<I', original, 0x3c, pe_header)
    original[pe_header:pe_header + 4] = b'PE\0\0'
    struct.pack_into('<H', original, pe_header + 20, 240)
    struct.pack_into('<H', original, optional_header, 0x20b)
    struct.pack_into('<I', original, optional_header + 108, 16)
    original.extend(payload)
    signed = original + bytes(-len(original) % 8)
    # This fixture represents only the PE layout. Windows checks certificate trust separately.
    table = struct.pack('<IHH8s', 16, 0x200, 2, b'fixture!')
    struct.pack_into('<I', signed, optional_header + 64, 12345)
    struct.pack_into('<II', signed, optional_header + 144, len(signed), len(table))
    signed.extend(table)
    return original, signed


class SignPathTests(unittest.TestCase):
    def test_signed_layout_for_all_alignment_cases(self):
        for extra in range(8):
            with self.subTest(extra=extra):
                original, signed = example_pair(b'payload!' + bytes(extra))
                verify_same_program('sample.exe', original, signed)

    def test_another_program_with_same_length(self):
        original, _ = example_pair(b'current bundle')
        _, substituted = example_pair(b'earlier bundle')
        with self.assertRaisesRegex(ValueError, 'differs from'):
            verify_same_program('sample.exe', original, substituted)

    def test_unrelated_changes_rejected(self):
        original, signed = example_pair(b'example')
        for offset in (2, 0x80 + 24 + 70, len(original) - 1, len(original)):
            with self.subTest(offset=offset):
                altered = signed.copy()
                altered[offset] ^= 1
                with self.assertRaisesRegex(ValueError, 'differs from'):
                    verify_same_program('sample.exe', original, altered)
        for altered in (original, signed[:-1], signed + b'extra'):
            with self.assertRaisesRegex(ValueError, 'embedded certificate'):
                verify_same_program('sample.exe', original, altered)


if __name__ == '__main__':
    unittest.main()
