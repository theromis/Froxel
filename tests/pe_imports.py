"""Checks of tools/pe_imports.py on small made-up Windows programs."""
import pathlib
import struct
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "tools"))
sys.modules.pop("pe_imports", None)
import pe_imports
import public_build


def program(names, bits=64):
    """A PE file with one section that holds only an import table."""
    pe, optional_size = 0x80, 240 if bits == 64 else 224
    raw, start = 0x400, 0x1000
    text = 20 * (len(names) + 1)
    table, strings = b"", b""
    for name in names:
        table += struct.pack("<IIIII", 0, 0, 0, start + text + len(strings), 0)
        strings += name.encode() + b"\0"
    body = table + bytes(20) + strings
    data = bytearray(raw) + body
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 0x3C, pe)
    data[pe : pe + 4] = b"PE\0\0"
    struct.pack_into("<HH12xHH", data, pe + 4, 0, 1, optional_size, 0)
    optional = pe + 24
    struct.pack_into("<H", data, optional, 0x20B if bits == 64 else 0x10B)
    struct.pack_into("<II", data, optional + (112 if bits == 64 else 96) + 8, start if names else 0, text)
    struct.pack_into("<8sIIII", data, optional + optional_size, b".rdata", len(body), start, len(body), raw)
    return bytes(data)


class ImportTests(unittest.TestCase):
    def test_lists_every_dll(self):
        for bits in (32, 64):
            names = ["KERNEL32.dll", "VCRUNTIME140.dll", "api-ms-win-crt-heap-l1-1-0.dll"]
            self.assertEqual(pe_imports.imports(program(names, bits)), names)
            self.assertEqual(pe_imports.runtime_imports(program(names, bits)), ["VCRUNTIME140.dll"])

    def test_a_static_runtime_passes(self):
        self.assertEqual(pe_imports.runtime_imports(program(["KERNEL32.dll", "d3d12.dll"])), [])
        self.assertEqual(pe_imports.imports(program([])), [])

    def test_refuses_another_file(self):
        with self.assertRaises(ValueError):
            pe_imports.imports(bytes(256))

    def test_only_windows_builds_link_the_runtime(self):
        self.assertTrue(public_build.target_flags("i686-pc-windows-msvc"))
        for triple in ("", "aarch64-linux-android", "wasm32-unknown-unknown", "x86_64-unknown-linux-gnu", "universal-apple-darwin"):
            self.assertEqual(public_build.target_flags(triple), [])


if __name__ == "__main__":
    unittest.main()
