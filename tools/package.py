#!/usr/bin/env python3
"""Assemble the Windows release package for Kite.

Usage:
    python tools/package.py --launcher path/to/kite.exe \
        --output dist/kite-windows-x64.zip

Produces an unpacked directory and a zip with the layout:

    kite.exe
    README.md
    LICENSE

Release builds ship **no extensions**: every extension lives in its own
repository and is installed from 设置 → 扩展商店. ``--extension`` is still
supported for local experiments and appends ``extensions/<name>.dll`` entries.

``--output dist/kite-windows-x64.zip`` writes ``dist/kite-windows-x64.zip`` and
the unpacked folder ``dist/kite-windows-x64/``.
"""

from __future__ import annotations

import argparse
import shutil
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--launcher", required=True, type=Path, help="path to kite.exe")
    parser.add_argument(
        "--extension",
        action="append",
        default=[],
        type=Path,
        help="path to an extension DLL (repeatable)",
    )
    parser.add_argument("--output", required=True, type=Path, help="output zip path")
    parser.add_argument("--readme", type=Path, default=ROOT / "README.md")
    parser.add_argument("--license", type=Path, default=ROOT / "LICENSE")
    args = parser.parse_args()

    launcher: Path = args.launcher.resolve()
    if not launcher.is_file():
        print(f"launcher not found: {launcher}", file=sys.stderr)
        return 1

    extensions: list[Path] = []
    seen: set[str] = set()
    for ext in args.extension:
        ext = ext.resolve()
        if not ext.is_file():
            print(f"extension not found: {ext}", file=sys.stderr)
            return 1
        if ext.name.lower() not in seen:
            seen.add(ext.name.lower())
            extensions.append(ext)

    output = args.output if args.output.is_absolute() else (Path.cwd() / args.output)
    output = output.resolve()
    unpacked = output.with_suffix("")

    with tempfile.TemporaryDirectory(prefix="kite-package-") as tmp:
        stage = Path(tmp)
        (stage / "extensions").mkdir()
        shutil.copy2(launcher, stage / launcher.name)
        for ext in extensions:
            shutil.copy2(ext, stage / "extensions" / ext.name)
        for src, name in ((args.readme, "README.md"), (args.license, "LICENSE")):
            if src.is_file():
                shutil.copy2(src, stage / name)

        output.parent.mkdir(parents=True, exist_ok=True)
        if output.exists():
            output.unlink()
        with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
            for path in sorted(stage.rglob("*")):
                if path.is_file():
                    archive.write(path, path.relative_to(stage).as_posix())

        if unpacked.exists():
            shutil.rmtree(unpacked)
        shutil.copytree(stage, unpacked)

    print(f"packaged {launcher.name} + {len(extensions)} extension(s)")
    for ext in extensions:
        print(f"  extensions/{ext.name}")
    print(f"zip: {output}")
    print(f"dir: {unpacked}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
