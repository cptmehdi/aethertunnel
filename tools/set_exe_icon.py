"""Embed assets/icon.ico into a built Windows .exe as its main icon.

Usage: python tools/set_exe_icon.py <path-to-exe> [path-to-ico]
"""

import ctypes
import struct
import sys
from ctypes import wintypes
from pathlib import Path

RT_ICON = 3
RT_GROUP_ICON = 14
LANG_NEUTRAL = 0

kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
kernel32.BeginUpdateResourceW.argtypes = [wintypes.LPCWSTR, wintypes.BOOL]
kernel32.BeginUpdateResourceW.restype = wintypes.HANDLE
kernel32.UpdateResourceW.argtypes = [
    wintypes.HANDLE,
    ctypes.c_void_p,
    ctypes.c_void_p,
    wintypes.WORD,
    ctypes.c_void_p,
    wintypes.DWORD,
]
kernel32.UpdateResourceW.restype = wintypes.BOOL
kernel32.EndUpdateResourceW.argtypes = [wintypes.HANDLE, wintypes.BOOL]
kernel32.EndUpdateResourceW.restype = wintypes.BOOL


def read_ico(path: Path):
    data = path.read_bytes()
    reserved, kind, count = struct.unpack_from("<HHH", data, 0)
    if reserved != 0 or kind != 1 or count == 0:
        raise SystemExit(f"{path} is not a valid icon file")
    images = []
    for index in range(count):
        width, height, colors, _, planes, bits, size, offset = struct.unpack_from(
            "<BBBBHHII", data, 6 + index * 16
        )
        image = data[offset : offset + size]
        if len(image) != size:
            raise SystemExit("icon image is shorter than its directory entry says")
        if planes == 0:
            planes = 1
        if bits == 0:
            bits = 32
        images.append((width, height, colors, planes, bits, image))
    return images


def update_resource(handle, resource_type, resource_id, payload):
    buffer = ctypes.create_string_buffer(payload, len(payload))
    ok = kernel32.UpdateResourceW(
        handle,
        ctypes.c_void_p(resource_type),
        ctypes.c_void_p(resource_id),
        LANG_NEUTRAL,
        ctypes.cast(buffer, ctypes.c_void_p),
        len(payload),
    )
    if not ok:
        raise SystemExit(f"UpdateResourceW failed: Windows error {ctypes.get_last_error()}")


def set_icon(exe: Path, ico: Path):
    images = read_ico(ico)
    # Each image goes into its own RT_ICON resource; ids start at 1.
    icon_ids = list(range(1, len(images) + 1))

    group = bytearray(struct.pack("<HHH", 0, 1, len(images)))
    for (width, height, colors, planes, bits, image), icon_id in zip(images, icon_ids):
        group += struct.pack(
            "<BBBBHHIH", width, height, colors, 0, planes, bits, len(image), icon_id
        )

    handle = kernel32.BeginUpdateResourceW(str(exe), False)
    if not handle:
        raise SystemExit(
            f"BeginUpdateResourceW failed for {exe}: Windows error {ctypes.get_last_error()}"
        )

    try:
        for (_, _, _, _, _, image), icon_id in zip(images, icon_ids):
            update_resource(handle, RT_ICON, icon_id, image)
        update_resource(handle, RT_GROUP_ICON, 1, bytes(group))
    except SystemExit:
        kernel32.EndUpdateResourceW(handle, True)
        raise

    if not kernel32.EndUpdateResourceW(handle, False):
        raise SystemExit(f"EndUpdateResourceW failed: Windows error {ctypes.get_last_error()}")

    print(f"embedded {len(images)} icon sizes into {exe}")


def main():
    if len(sys.argv) not in (2, 3):
        raise SystemExit("Usage: python tools/set_exe_icon.py <exe> [ico]")
    exe = Path(sys.argv[1])
    ico = Path(sys.argv[2]) if len(sys.argv) == 3 else Path("assets/icon.ico")
    if not exe.is_file():
        raise SystemExit(f"{exe} does not exist")
    if not ico.is_file():
        raise SystemExit(f"{ico} does not exist")
    set_icon(exe, ico)


if __name__ == "__main__":
    main()
