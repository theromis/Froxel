#!/usr/bin/env python3
"""Rebuild assets/icons/Phosphor.ttf, the subset of Phosphor Icons the editor draws.

The glyphs are the codepoints in the `glyph` module of src/icons.rs, so adding
an icon is one constant there and one run of this script:

    .venv/bin/python tools/icon_font.py /path/to/Phosphor.ttf

The full font is Phosphor Regular from the @phosphor-icons/web package
(src/regular/Phosphor.ttf, MIT; 2.1.2 at the time of writing). The script
needs fontTools (`.venv/bin/pip install fonttools`). With `--check` it only
reports codepoints in src/icons.rs that the vendored subset lacks.
"""

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "src" / "icons.rs"
SUBSET = ROOT / "assets" / "icons" / "Phosphor.ttf"


def codepoints() -> list[int]:
    source = ICONS.read_text()
    module = re.search(r"pub mod glyph \{(.*?)\n\}", source, re.S)
    if not module:
        sys.exit("src/icons.rs has no `pub mod glyph` block")
    found = re.findall(r"'\\u\{([0-9A-Fa-f]+)\}'", module.group(1))
    return sorted({int(code, 16) for code in found})


def missing(font_path: Path, wanted: list[int]) -> list[int]:
    from fontTools.ttLib import TTFont

    cmap = TTFont(font_path).getBestCmap()
    return [code for code in wanted if code not in cmap]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("full", nargs="?", type=Path, help="the full Phosphor.ttf")
    parser.add_argument("--check", action="store_true", help="only check the subset")
    args = parser.parse_args()
    wanted = codepoints()
    if args.check:
        gaps = missing(SUBSET, wanted)
        if gaps:
            sys.exit("missing from the subset: " + ", ".join(f"U+{c:04X}" for c in gaps))
        print(f"{len(wanted)} glyphs, all in {SUBSET.relative_to(ROOT)}")
        return
    if not args.full:
        parser.error("give the full Phosphor.ttf, or --check")
    gaps = missing(args.full, wanted)
    if gaps:
        sys.exit("not in the full font: " + ", ".join(f"U+{c:04X}" for c in gaps))

    from fontTools import subset

    options = subset.Options()
    options.layout_features = []
    options.name_IDs = ["*"]
    options.notdef_outline = True
    font = subset.load_font(str(args.full), options)
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=wanted)
    subsetter.subset(font)
    subset.save_font(font, str(SUBSET), options)
    print(f"{len(wanted)} glyphs, {SUBSET.stat().st_size} bytes -> {SUBSET.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
