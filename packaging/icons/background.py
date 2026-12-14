"""Shared blue gradient for Froxel tiles."""
from PIL import Image, ImageDraw

S = 1024
TILE = 824
OFF = (S - TILE) // 2


def background():
    grad = Image.new("RGB", (S, S))
    draw = ImageDraw.Draw(grad)
    for i in range(2 * S):
        t = max(0, min(1, (i - 2 * OFF) / (2 * TILE)))
        rgb = tuple(round(a + (b - a) * t) for a, b in zip((19, 206, 255), (49, 50, 223)))
        draw.line((i, 0, 0, i), fill=rgb)
    return grad
