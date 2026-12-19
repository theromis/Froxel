#!/usr/bin/env python3
"""List the DLLs a Windows program needs to start, and refuse the Visual C++ runtime.

    python3 tools/pe_imports.py froxel.exe

tools/public_build.py links the C runtime into froxel.exe (`+crt-static`), so it starts on
a Windows without the Visual C++ redistributable. This reads the import table of the file
(no Windows tools needed) and fails when the runtime's DLLs are in it again.
"""
import struct
import sys
from pathlib import Path

# VCRUNTIME140, VCRUNTIME140_1, MSVCP140 and the like. The Universal CRT
# (api-ms-win-crt-*) is part of Windows 10 and later.
RUNTIME = ("vcruntime", "msvcp", "msvcr", "concrt")


def imports(data):
    """The names in the import table of a PE file, 32 or 64 bit."""
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[:2] != b"MZ" or data[pe : pe + 4] != b"PE\0\0":
        raise ValueError("not a Windows program")
    count, optional_size = struct.unpack_from("<H12xH", data, pe + 6)
    optional = pe + 24
    magic = struct.unpack_from("<H", data, optional)[0]
    directories = optional + {0x10B: 96, 0x20B: 112}[magic]
    table = struct.unpack_from("<I", data, directories + 8)[0]
    if not table:
        return []
    sections = [struct.unpack_from("<IIII", data, optional + optional_size + 40 * i + 8) for i in range(count)]

    def offset(address):
        for size, start, raw_size, raw in sections:
            if start <= address < start + max(size, raw_size):
                return raw + address - start
        raise ValueError(f"address {address:#x} is in no section")

    names, entry = [], offset(table)
    while name := struct.unpack_from("<I", data, entry + 12)[0]:
        at = offset(name)
        names.append(data[at : data.index(b"\0", at)].decode("ascii"))
        entry += 20
    return names


def runtime_imports(data):
    """The Visual C++ runtime DLLs among them."""
    return [name for name in imports(data) if name.lower().startswith(RUNTIME)]


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("pe_imports: give one .exe")
    program = Path(sys.argv[1]).read_bytes()
    print("\n".join(imports(program)))
    if needed := runtime_imports(program):
        sys.exit(f"pe_imports: {sys.argv[1]} needs the Visual C++ runtime: {', '.join(needed)}")
