"""Build all Froxel icons with Pillow."""
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageChops
from background import S, TILE, OFF, background

HERE = Path(__file__).resolve().parent
tile, off = TILE, OFF
grad = background()

shape = Image.new("L", (S, S), 0)
ImageDraw.Draw(shape).rounded_rectangle([off, off, off + tile - 1, off + tile - 1], radius=185, fill=255)
icon = Image.new("RGBA", (S, S), (0, 0, 0, 0))
icon.paste(grad, (0, 0), shape)


# Three rounded rhombi leave a blue Y between the faces.
faces = [
    ([(512, 235), (738, 365), (512, 495), (286, 365)], "#ffffff"),
    ([(272, 390), (498, 520), (498, 781), (272, 651)], "#f2faff"),
    ([(526, 520), (752, 390), (752, 651), (526, 781)], "#dceeff"),
]
cube = Image.new("RGBA", (S, S))
for vertices, color in faces:
    mask = Image.new("L", (S, S))
    ImageDraw.Draw(mask).polygon(vertices, fill=255)
    # Smooth the corners while preserving the straight edges.
    mask = mask.filter(ImageFilter.GaussianBlur(23)).point(lambda v: min(255, max(0, (v - 124) * 36)))
    cube.paste(color, mask=mask)
shadow = ImageChops.offset(cube.getchannel("A"), 0, 25).filter(ImageFilter.GaussianBlur(19))
icon.paste("#001567", mask=ImageChops.multiply(shape, shadow.point(lambda v: v * 0.5)))
icon = Image.alpha_composite(icon, cube)
# The macOS drop shadow under the tile.
base = Image.new("RGBA", (S, S), (0, 0, 0, 0))
sh = shape.filter(ImageFilter.GaussianBlur(14)).point(lambda v: v * 0.35)
sh = ImageChops.offset(sh, 0, 10)
blk = Image.new("RGBA", (S, S), (0, 0, 0, 255)); blk.putalpha(sh)
out = Image.alpha_composite(Image.alpha_composite(base, blk), icon)

# Full-bleed tile (no margin) for Windows/Linux, where icons are not padded.
full = icon.crop((off, off, off + tile, off + tile)).resize((S, S), Image.LANCZOS)


mac = out
tile = full
mac.save(HERE / "froxel-macos.png", optimize=True)
mac.resize((256, 256), Image.LANCZOS).save(HERE / "froxel-macos-256.png", optimize=True)
tile.save(HERE / "froxel.png", optimize=True)
tile.save(HERE / "froxel.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
for s in (16, 32, 48, 64, 128, 256, 512):
    tile.resize((s, s), Image.LANCZOS).save(HERE / "hicolor" / f"{s}x{s}.png", optimize=True)
mac.save(HERE / "Froxel.icns")
subprocess.run([sys.executable, str(HERE / "make_ios_icon.py")], check=True)

for density, size in zip(("m", "h", "xh", "xxh", "xxxh"), (48, 72, 96, 144, 192)):
    dest = HERE.parent / "android/res" / f"mipmap-{density}dpi"
    tile.resize((size, size), Image.LANCZOS).save(dest / "ic_launcher.png")
with Image.open(HERE / "froxel-ios.png") as store:
    store.resize((512, 512), Image.LANCZOS).save(
        HERE.parents[1] / "fastlane/metadata/android/en-US/images/icon.png"
    )
subprocess.run([sys.executable, str(HERE.parent / "windows/make_logos.py")], check=True)
