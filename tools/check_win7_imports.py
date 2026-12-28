#!/usr/bin/env python3
"""Verifies that an executable only imports functions that Windows 7 SP1 has.

A single missing import keeps a program from starting at all, with nothing more
than "entry point not found". Every import is therefore looked up in Microsoft's
Win32 metadata, which records the minimum Windows version of each function.

Usage: check_win7_imports.py FILE.exe [FILE.exe ...]
The metadata package (7 MB) is downloaded once into target/cache.
"""

import hashlib
import io
import pathlib
import struct
import sys
import urllib.request
import zipfile

VERSION = "71.0.60-preview"
SHA256 = "4ed9996a959a819b6e81b86f6a394319aec0cc4d0e54c216daef12e95694c712"
URL = (
    "https://api.nuget.org/v3-flatcontainer/microsoft.windows.sdk.win32metadata/"
    f"{VERSION}/microsoft.windows.sdk.win32metadata.{VERSION}.nupkg"
)
WINDOWS_7_SP1 = (6, 1, 7601)

# The metadata names some releases instead of numbering them.
SERVERS = {
    "server2000": (5, 0), "server2003": (5, 2), "server2008": (6, 0, 6001), "server2012": (6, 2),
    "server2016": (10, 0, 14393), "server2019": (10, 0, 17763), "server2022": (10, 0, 20348),
}

# DLLs present on every Windows 7 installation. msvcrt.dll is the C runtime that
# ships with the system, unlike the UCRT, which needs an update there.
SYSTEM_DLLS = {
    "advapi32.dll", "bcrypt.dll", "comctl32.dll", "comdlg32.dll", "crypt32.dll", "dwmapi.dll", "gdi32.dll",
    "imm32.dll", "kernel32.dll", "msimg32.dll", "msvcrt.dll", "ntdll.dll", "ole32.dll", "oleaut32.dll", "secur32.dll",
    "shell32.dll", "shlwapi.dll", "user32.dll", "userenv.dll", "uxtheme.dll", "version.dll", "winmm.dll",
    "winspool.drv", "ws2_32.dll",
}
# Not covered by the metadata, each checked by hand.
KNOWN = {
    ("ntdll.dll", "RtlNtStatusToDosError"),  # Windows XP
    ("ntdll.dll", "NtCreateFile"),  # Windows 2000
    ("ntdll.dll", "NtReadFile"),  # Windows 2000
    ("ntdll.dll", "NtWriteFile"),  # Windows 2000
    ("ntdll.dll", "NtOpenFile"),  # Windows 2000
    ("ntdll.dll", "NtCreateNamedPipeFile"),  # Windows 2000
    ("ntdll.dll", "NtDeviceIoControlFile"),  # Windows 2000
    ("ntdll.dll", "NtCancelIoFileEx"),  # Windows Vista, for CancelIoEx
    ("ntdll.dll", "NtCreateKeyedEvent"),  # Windows XP
    ("ntdll.dll", "NtReleaseKeyedEvent"),  # Windows XP
    ("ntdll.dll", "NtWaitForKeyedEvent"),  # Windows XP
    ("advapi32.dll", "SystemFunction036"),  # RtlGenRandom, Windows XP
    ("ntdll.dll", "RtlGetVersion"),  # Windows 2000
    ("kernel32.dll", "__C_specific_handler"),  # 64-bit only; exported since Windows Vista
}

# For these the metadata gives the release that opened them to store apps
# (8.1). Desktop programs have had them since Windows 2000.
WINSOCK = {
    "WSADuplicateSocketW", "WSAGetLastError", "WSAIoctl", "WSARecv", "WSASend", "WSASocketW", "WSAStartup", "bind", "closesocket", "freeaddrinfo", "getaddrinfo", "getpeername",
    "getsockopt", "ioctlsocket", "recv", "select", "send", "setsockopt", "shutdown",
}


class Sections:
    """Maps virtual addresses of a PE file to file offsets."""

    def __init__(self, data):
        self.data = data
        pe = struct.unpack_from("<I", data, 0x3C)[0]
        if data[pe : pe + 4] != b"PE\0\0":
            raise ValueError("not a PE file")
        count, optional_size = struct.unpack_from("<H12xH", data, pe + 6)
        self.optional = pe + 24
        self.is64 = struct.unpack_from("<H", data, self.optional)[0] == 0x20B
        self.directories = self.optional + (112 if self.is64 else 96)
        self.subsystem_version = struct.unpack_from("<HH", data, self.optional + 48)
        first = self.optional + optional_size
        self.sections = [struct.unpack_from("<IIII", data, first + 40 * i + 8) for i in range(count)]

    def offset(self, rva):
        for size, address, raw_size, raw in self.sections:
            if address <= rva < address + max(size, raw_size):
                return raw + rva - address
        raise ValueError(f"address {rva:#x} is outside the file")

    def text(self, rva):
        start = self.offset(rva)
        return self.data[start : self.data.index(b"\0", start)].decode()

    def directory(self, index):
        return struct.unpack_from("<II", self.data, self.directories + 8 * index)


def imports(data):
    """Yields (dll, function) for normal and delay-loaded imports."""
    pe = Sections(data)
    width, code, ordinal = (8, "<Q", 1 << 63) if pe.is64 else (4, "<I", 1 << 31)
    tables = []
    rva, _ = pe.directory(1)
    at = pe.offset(rva) if rva else None
    while at is not None:
        lookup, _, _, name, thunk = struct.unpack_from("<5I", data, at)
        if not name:
            break
        tables.append((name, lookup or thunk))
        at += 20
    rva, _ = pe.directory(13)
    at = pe.offset(rva) if rva else None
    while at is not None:
        _, name, _, _, lookup = struct.unpack_from("<5I", data, at)
        if not name:
            break
        tables.append((name, lookup))
        at += 32
    for name, lookup in tables:
        dll, at = pe.text(name).lower(), pe.offset(lookup)
        while entry := struct.unpack_from(code, data, at)[0]:
            yield dll, f"#{entry & 0xFFFF}" if entry & ordinal else pe.text((entry & 0x7FFFFFFF) + 2)
            at += width


# Column types of the ECMA-335 metadata tables up to ImplMap. An integer is an
# index into that table; a tuple is a coded index: tag bits, then its tables.
TYPE = (2, 2, 1, 0x1B)
CONSTANT = (2, 4, 8, 0x17)
ATTRIBUTE = (5, 6, 4, 1, 2, 8, 9, 10, 0, 14, 0x17, 0x14, 0x11, 0x1A, 0x1B, 0x20, 0x23, 0x26, 0x27, 0x28, 0x2A, 0x2C, 0x2B)
ATTRIBUTE_TYPE = (3, None, None, 6, 10)
MEMBER_PARENT = (3, 2, 1, 0x1A, 6, 0x1B)
METHOD = (1, 6, 10)
SCHEMA = {
    0x00: ["u2", "str", "guid", "guid", "guid"],
    0x01: [(2, 0, 0x1A, 0x23, 1), "str", "str"],
    0x02: ["u4", "str", "str", TYPE, 4, 6],
    0x03: [4],
    0x04: ["u2", "str", "blob"],
    0x05: [6],
    0x06: ["u4", "u2", "u2", "str", "blob", 8],
    0x07: [8],
    0x08: ["u2", "u2", "str"],
    0x09: [2, TYPE],
    0x0A: [MEMBER_PARENT, "str", "blob"],
    0x0B: ["u2", CONSTANT, "blob"],
    0x0C: [ATTRIBUTE, ATTRIBUTE_TYPE, "blob"],
    0x0D: [(1, 4, 8), "blob"],
    0x0E: ["u2", (2, 2, 6, 0x20), "blob"],
    0x0F: ["u2", "u4", 2],
    0x10: ["u4", 4],
    0x11: ["blob"],
    0x12: [2, 0x14],
    0x13: [0x14],
    0x14: ["u2", "str", TYPE],
    0x15: [2, 0x17],
    0x16: [0x17],
    0x17: ["u2", "str", "blob"],
    0x18: ["u2", 6, (1, 0x14, 0x17)],
    0x19: [2, METHOD, METHOD],
    0x1A: ["str"],
    0x1B: ["blob"],
    0x1C: ["u2", (1, 4, 6), "str", 0x1A],
}


def minimum_versions(winmd):
    """Returns {(dll, function): version tuple}; () where none is recorded."""
    pe = Sections(winmd)
    cli = pe.offset(pe.directory(14)[0])
    root = pe.offset(struct.unpack_from("<I", winmd, cli + 8)[0])
    at = root + 16 + struct.unpack_from("<I", winmd, root + 12)[0]
    streams = {}
    count = struct.unpack_from("<H", winmd, at + 2)[0]
    at += 4
    for _ in range(count):
        offset, size = struct.unpack_from("<II", winmd, at)
        end = winmd.index(b"\0", at + 8)
        name = winmd[at + 8 : end].decode()
        streams[name] = winmd[root + offset : root + offset + size]
        at += 8 + (end - at - 8) // 4 * 4 + 4

    tables = streams["#~"]
    heaps = tables[6]
    valid = struct.unpack_from("<Q", tables, 8)[0]
    present = [i for i in range(64) if valid >> i & 1]
    rows = dict(zip(present, struct.unpack_from(f"<{len(present)}I", tables, 24)))
    at = 24 + 4 * len(present)

    def column(kind):
        wide = {"str": heaps & 1, "guid": heaps & 2, "blob": heaps & 4}
        if kind in ("u2", "u4"):
            return "H" if kind == "u2" else "I"
        if isinstance(kind, str):
            return "I" if wide[kind] else "H"
        if isinstance(kind, tuple):
            largest = max(rows.get(t, 0) for t in kind[1:] if t is not None)
            return "I" if largest >= 1 << (16 - kind[0]) else "H"
        return "I" if rows.get(kind, 0) >= 1 << 16 else "H"

    content = {}
    for table in present:
        if table > 0x1C:
            break
        layout = struct.Struct("<" + "".join(column(kind) for kind in SCHEMA[table]))
        size = layout.size * rows[table]
        content[table] = list(layout.iter_unpack(tables[at : at + size]))
        at += size

    def text(index):
        heap = streams["#Strings"]
        return heap[index : heap.index(b"\0", index)].decode()

    type_refs, type_defs = content[0x01], content[0x02]
    methods, members, modules = content[0x06], content.get(0x0A, []), content[0x1A]

    def attribute_name(coded):
        tag, row = coded & 7, (coded >> 3) - 1
        if tag == 3:
            parent = members[row][0]
            return text(type_refs[(parent >> 3) - 1][1]) if parent & 7 == 1 else ""
        owner = [t for t in type_defs if t[5] - 1 <= row][-1]
        return text(owner[1])

    names, versions = {}, {}
    for parent, kind, blob in content[0x0C]:
        if parent & 31 != 0:  # Only attributes on methods.
            continue
        if kind not in names:
            names[kind] = attribute_name(kind)
        if names[kind] == "SupportedOSPlatformAttribute":
            heap = streams["#Blob"]
            first = heap[blob]
            blob += 1 if first < 0x80 else 2
            length = heap[blob + 2]
            value = heap[blob + 3 : blob + 3 + length].decode()
            number = value.removeprefix("windows")
            if number.startswith("server"):
                versions[parent >> 5] = SERVERS[number]
            else:
                versions[parent >> 5] = tuple(int(part) for part in number.split(".") if part)

    found = {}
    for _, forwarded, name, module in content[0x1C]:
        row = forwarded >> 1
        dll = text(modules[module - 1][0]).lower()
        dll = dll if "." in dll else dll + ".dll"
        key = (dll, text(name))
        version = versions.get(row, ())
        found[key] = min(found.get(key, version), version)
    return found


def metadata():
    cache = pathlib.Path(__file__).resolve().parent.parent / "target/cache" / f"win32metadata-{VERSION}.nupkg"
    if not cache.exists():
        cache.parent.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(URL, timeout=60) as reply:
            cache.write_bytes(reply.read())
    package = cache.read_bytes()
    if hashlib.sha256(package).hexdigest() != SHA256:
        sys.exit(f"{cache} does not have the expected checksum")
    with zipfile.ZipFile(io.BytesIO(package)) as archive:
        return minimum_versions(archive.read("Windows.Win32.winmd"))


def main():
    versions = metadata()
    # Guards against a parser that silently finds nothing.
    assert versions["user32.dll", "GetDpiForWindow"] > WINDOWS_7_SP1
    assert versions["gdi32.dll", "BitBlt"] < WINDOWS_7_SP1
    failed = False
    for path in sys.argv[1:]:
        data = pathlib.Path(path).read_bytes()
        subsystem = Sections(data).subsystem_version
        problems = [f"needs subsystem version {subsystem}"] if subsystem > (6, 1) else []
        # Loaded at run time by some libraries, which abort when it is missing.
        for name in (b"bcryptprimitives.dll", b"ProcessPrng"):
            if name in data or name.decode().encode("utf-16-le") in data:
                problems.append(f"refers to {name.decode()}, which needs Windows 8 or later")
        listed = sorted(set(imports(data)))
        for dll, function in listed:
            version = versions.get((dll, function))
            if dll == "ws2_32.dll" and function in WINSOCK:
                continue
            if dll not in SYSTEM_DLLS:
                problems.append(f"{dll}!{function}: this DLL is not part of Windows 7")
            elif version is None and dll != "msvcrt.dll" and (dll, function) not in KNOWN:
                problems.append(f"{dll}!{function}: not in the metadata, check by hand")
            elif version and version > WINDOWS_7_SP1:
                problems.append(f"{dll}!{function}: needs Windows {'.'.join(map(str, version))}")
        print(f"{path}: {len(listed)} imports from {len({d for d, _ in listed})} DLLs, {len(problems)} problem(s)")
        for problem in problems:
            print(f"  {problem}")
        failed |= bool(problems)
    sys.exit(failed)


if __name__ == "__main__":
    main()
