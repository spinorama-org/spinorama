"""Reject Windows release binaries built with GPUI's empty shader stubs."""

import argparse
import re
import struct
from pathlib import Path


def shader_stages(executable: bytes) -> set[int]:
    stages = set()
    for match in re.finditer(b"DXBC", executable):
        start = match.start()
        if start + 32 > len(executable):
            continue

        # A DXBC container begins with its magic, checksum, and chunk table.
        version, container_size, chunk_count = struct.unpack_from(
            "<III", executable, start + 20
        )
        table_end = 32 + 4 * chunk_count
        if (
            version != 1
            or table_end > container_size
            or start + container_size > len(executable)
        ):
            continue

        for index in range(chunk_count):
            (offset,) = struct.unpack_from("<I", executable, start + 32 + 4 * index)
            if offset < table_end or offset + 16 > container_size:
                continue
            tag, length, program_token, word_count = struct.unpack_from(
                "<4sIII", executable, start + offset
            )
            if tag not in (b"SHDR", b"SHEX") or (program_token & 0xFFFF) != 0x41:
                continue
            if (
                word_count > 2
                and word_count * 4 == length
                and offset + 8 + length <= container_size
            ):
                stages.add(program_token >> 16)
    return stages


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    args = parser.parse_args()
    try:
        executable = args.executable.read_bytes()
    except OSError as error:
        parser.exit(1, f"{error}\n")
    # GPUI compiles pixel (0) and vertex (1) shaders for Shader Model 4.1.
    if not {0, 1} <= shader_stages(executable):
        parser.exit(
            1,
            "Spinorama is missing its Direct3D shaders. Rebuild with Windows SDK "
            "fxc.exe, or set GPUI_FXC_PATH to a host-runnable FXC wrapper and use "
            "a fresh Cargo target directory.\n",
        )


if __name__ == "__main__":
    main()
