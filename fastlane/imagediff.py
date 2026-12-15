#!/usr/bin/env python3
"""Compare two folders of store images by what they show, not by their bytes.

    imagediff.py <store dir> <our dir>

The App Store serves a screenshot re-encoded on every download, so two downloads of the same picture differ in bytes.
Each pair with the same relative path is compared at 64 x 64 in RGB; a mean difference above 3 (of 255), or another
size, counts as changed. Prints missing, extra and changed files; exits 1 if any. Needs Pillow.
"""

import pathlib
import sys

from PIL import Image, ImageChops, ImageStat

EXTS = {".png", ".jpg", ".jpeg"}


def images(root):
    return {p.relative_to(root): p for p in root.rglob("*") if p.suffix.lower() in EXTS}


def changed(a, b):
    with Image.open(a) as ia, Image.open(b) as ib:
        if ia.size != ib.size:
            return "size %dx%d -> %dx%d" % (ia.size + ib.size)
        sa = ia.convert("RGB").resize((64, 64))
        sb = ib.convert("RGB").resize((64, 64))
        diff = sum(ImageStat.Stat(ImageChops.difference(sa, sb)).mean) / 3
        return "picture differs (%.1f)" % diff if diff > 3 else None


def main():
    store, ours = (pathlib.Path(p) for p in sys.argv[1:3])
    a, b = images(store), images(ours)
    lines = ["only in the store: %s" % p for p in sorted(a.keys() - b.keys())]
    lines += ["only here: %s" % p for p in sorted(b.keys() - a.keys())]
    for p in sorted(a.keys() & b.keys()):
        why = changed(a[p], b[p])
        if why:
            lines.append("changed: %s (%s)" % (p, why))
    print("\n".join(lines))
    return 1 if lines else 0


if __name__ == "__main__":
    sys.exit(main())
