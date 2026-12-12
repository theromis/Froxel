#!/usr/bin/env python3
"""Check that a froxel binary denoises with Open Image Denoise.

    python3 tools/check_oidn.py target/release/froxel

Renders examples/frog.vox at 32 x 32 with `denoiser: "oidn"` (an error when
the library does not load) and checks the reply says `"denoiser": "oidn"`.
The release workflow runs it after tools/fetch_oidn.py.
"""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__.strip().splitlines()[2].strip())
    binary = sys.argv[1]
    root = Path(__file__).resolve().parent.parent
    with tempfile.TemporaryDirectory() as scratch:
        out = os.path.join(scratch, "oidn.png")
        args = {
            "path": out,
            "width": 32,
            "height": 32,
            "samples": 2,
            "denoiser": "oidn",
        }
        run = subprocess.run(
            [binary, "run", "render", "--input", str(root / "examples" / "frog.vox"), "--json", json.dumps(args)],
            capture_output=True,
            text=True,
        )
        if run.returncode != 0:
            sys.exit(f"check_oidn: {binary} failed:\n{run.stdout}{run.stderr}")
        reply = json.loads(run.stdout)
        if reply.get("denoiser") != "oidn" or not os.path.getsize(out):
            sys.exit(f"check_oidn: no Open Image Denoise in the reply: {run.stdout}")
    print(f"check_oidn: {binary} denoises with Open Image Denoise")


if __name__ == "__main__":
    main()
