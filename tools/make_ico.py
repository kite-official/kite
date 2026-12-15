#!/usr/bin/env python3
"""Convert a PNG image into a multi-size Windows ``.ico`` file.

Usage:
    python tools/make_ico.py assets/icon.png dist/kite.ico

The icon entries are written as classic 32-bit BGRA DIBs (the format every
Windows shell / installer tool understands), downscaled with a premultiplied
box filter. Only the Python standard library is used, so the release workflow
does not need Pillow on the runner.

Input requirements: 8-bit RGB or RGBA, non-interlaced PNG.
"""

from __future__ import annotations

import argparse
import struct
import sys
import zlib
from pathlib import Path

PNG_MAGIC = b"\x89PNG\r\n\x1a\n"
# Sizes Windows asks for; entries larger than the source are skipped.
CANDIDATE_SIZES = (256, 128, 64, 48, 32, 24, 16)


def read_png(path: Path) -> tuple[int, int, list[list[tuple[int, int, int, int]]]]:
    data = path.read_bytes()
    if data[:8] != PNG_MAGIC:
        raise ValueError(f"{path} is not a PNG file")

    width = height = 0
    bit_depth = color_type = interlace = 0
    idat = bytearray()
    pos = 8
    while pos + 8 <= len(data):
        (length,) = struct.unpack(">I", data[pos : pos + 4])
        chunk_type = data[pos + 4 : pos + 8]
        chunk = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if chunk_type == b"IHDR":
            width, height, bit_depth, color_type, _comp, _filt, interlace = struct.unpack(
                ">IIBBBBB", chunk
            )
        elif chunk_type == b"IDAT":
            idat += chunk
        elif chunk_type == b"IEND":
            break

    if bit_depth != 8 or color_type not in (2, 6) or interlace != 0:
        raise ValueError(
            "only 8-bit RGB/RGBA non-interlaced PNG files are supported "
            f"(got depth={bit_depth}, color_type={color_type}, interlace={interlace})"
        )
    if width == 0 or height == 0:
        raise ValueError("invalid PNG dimensions")

    channels = 4 if color_type == 6 else 3
    raw = zlib.decompress(bytes(idat))
    stride = width * channels
    if len(raw) < (stride + 1) * height:
        raise ValueError("truncated PNG image data")

    rows: list[bytearray] = []
    previous = bytearray(stride)
    offset = 0
    for _ in range(height):
        filter_type = raw[offset]
        offset += 1
        line = bytearray(raw[offset : offset + stride])
        offset += stride
        if filter_type == 1:  # Sub
            for index in range(channels, stride):
                line[index] = (line[index] + line[index - channels]) & 0xFF
        elif filter_type == 2:  # Up
            for index in range(stride):
                line[index] = (line[index] + previous[index]) & 0xFF
        elif filter_type == 3:  # Average
            for index in range(stride):
                left = line[index - channels] if index >= channels else 0
                line[index] = (line[index] + ((left + previous[index]) >> 1)) & 0xFF
        elif filter_type == 4:  # Paeth
            for index in range(stride):
                left = line[index - channels] if index >= channels else 0
                up = previous[index]
                up_left = previous[index - channels] if index >= channels else 0
                estimate = left + up - up_left
                dist_left = abs(estimate - left)
                dist_up = abs(estimate - up)
                dist_up_left = abs(estimate - up_left)
                if dist_left <= dist_up and dist_left <= dist_up_left:
                    predictor = left
                elif dist_up <= dist_up_left:
                    predictor = up
                else:
                    predictor = up_left
                line[index] = (line[index] + predictor) & 0xFF
        elif filter_type != 0:
            raise ValueError(f"unsupported PNG filter type {filter_type}")
        rows.append(line)
        previous = line

    pixels: list[list[tuple[int, int, int, int]]] = []
    for line in rows:
        row: list[tuple[int, int, int, int]] = []
        for x in range(width):
            base = x * channels
            if channels == 4:
                row.append((line[base], line[base + 1], line[base + 2], line[base + 3]))
            else:
                row.append((line[base], line[base + 1], line[base + 2], 255))
        pixels.append(row)
    return width, height, pixels


def resize(
    pixels: list[list[tuple[int, int, int, int]]], width: int, height: int, size: int
) -> list[list[tuple[int, int, int, int]]]:
    """Box-filter downscale with premultiplied alpha."""
    out: list[list[tuple[int, int, int, int]]] = []
    for y in range(size):
        y0 = y * height // size
        y1 = min(height, max(y0 + 1, (y + 1) * height // size))
        row: list[tuple[int, int, int, int]] = []
        for x in range(size):
            x0 = x * width // size
            x1 = min(width, max(x0 + 1, (x + 1) * width // size))
            red = green = blue = alpha = 0
            count = 0
            for yy in range(y0, y1):
                for xx in range(x0, x1):
                    pr, pg, pb, pa = pixels[yy][xx]
                    red += pr * pa
                    green += pg * pa
                    blue += pb * pa
                    alpha += pa
                    count += 1
            if count == 0 or alpha == 0:
                row.append((0, 0, 0, 0))
            else:
                row.append((red // alpha, green // alpha, blue // alpha, alpha // count))
        out.append(row)
    return out


def dib_entry(pixels: list[list[tuple[int, int, int, int]]], size: int) -> bytes:
    header = struct.pack(
        "<IiiHHIIiiII",
        40,  # biSize
        size,  # biWidth
        size * 2,  # biHeight (XOR + AND mask)
        1,  # biPlanes
        32,  # biBitCount
        0,  # biCompression (BI_RGB)
        size * size * 4,  # biSizeImage
        0,
        0,
        0,
        0,
    )
    body = bytearray()
    mask_row = ((size + 31) // 32) * 4
    mask = bytearray()
    for y in range(size - 1, -1, -1):  # DIBs are bottom-up
        row = pixels[y]
        for red, green, blue, alpha in row:
            body += bytes((blue, green, red, alpha))
        bits = bytearray(mask_row)
        for x, pixel in enumerate(row):
            if pixel[3] == 0:
                bits[x // 8] |= 0x80 >> (x % 8)
        mask += bits
    return header + bytes(body) + bytes(mask)


def build_ico(width: int, height: int, pixels: list[list[tuple[int, int, int, int]]]) -> bytes:
    largest = max(width, height)
    sizes = [size for size in CANDIDATE_SIZES if size <= largest]
    if not sizes:
        sizes = [largest]
    entries = [(size, dib_entry(resize(pixels, width, height, size), size)) for size in sizes]

    header = struct.pack("<HHH", 0, 1, len(entries))
    directory = bytearray()
    offset = len(header) + 16 * len(entries)
    for size, blob in entries:
        directory += struct.pack(
            "<BBBBHHII",
            size if size < 256 else 0,
            size if size < 256 else 0,
            0,
            0,
            1,
            32,
            len(blob),
            offset,
        )
        offset += len(blob)
    return header + bytes(directory) + b"".join(blob for _size, blob in entries)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="input PNG file")
    parser.add_argument("output", type=Path, help="output .ico file")
    args = parser.parse_args()

    try:
        width, height, pixels = read_png(args.source)
    except (OSError, ValueError, zlib.error) as error:
        print(f"make_ico: {error}", file=sys.stderr)
        return 1

    ico = build_ico(width, height, pixels)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(ico)
    print(f"wrote {args.output} ({len(ico)} bytes) from {width}x{height} {args.source}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
