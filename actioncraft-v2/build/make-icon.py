"""Cuts the figure out of art.jpg and makes the icon: TARDIS blue, see-through. Needs numpy, scipy and Pillow."""
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFilter
from scipy import ndimage as nd
here = Path(__file__).parent
a = np.asarray(Image.open(here / "art.jpg").convert("RGB")).astype(float)
rust = a[..., 0] - a[..., 2]
m = nd.binary_opening(rust < 24)
l, n = nd.label(m)
m = l == 1 + np.argmax(nd.sum(m, l, range(1, n + 1)))
m = nd.binary_fill_holes(nd.binary_closing(m, iterations=3))
hole, n = nd.label(nd.binary_opening(m & (rust > 38)))          # background seen between the arm and the body
for i in range(1, n + 1):
    if (hole == i).sum() > 60:
        m &= ~nd.binary_dilation(hole == i, iterations=1)
m = nd.binary_opening(m, iterations=2)
l, n = nd.label(m)
m = l == 1 + np.argmax(nd.sum(m, l, range(1, n + 1)))
grey = a.mean(2, keepdims=True)
rgb = np.where(rust[..., None] > 14, grey * .8, a)              # no rust tint left round the edge
alpha = np.clip(nd.gaussian_filter(m.astype(float), .9) * 1.5 - .35, 0, 1)
fig = Image.fromarray(np.dstack([rgb, alpha * 255]).astype(np.uint8))
fig = fig.crop(fig.getbbox())


def tile(size, part=1.0):
    big = 1024
    box = Image.new("L", (big, big))
    ImageDraw.Draw(box).rounded_rectangle((24, 24, big - 24, big - 24), 190, fill=255)
    y = np.linspace(0, 1, big)[:, None, None]
    col = np.array([12, 88, 158]) * (1 - y) + np.array([0, 48, 96]) * y
    pane = Image.fromarray(np.dstack([np.broadcast_to(col, (big, big, 3)), np.asarray(box) * .78]).astype(np.uint8))
    f = fig.crop((0, 0, fig.width, int(fig.height * part)))
    k = 900 / f.height if part == 1 else 940 / f.height
    f = f.resize((int(f.width * k), int(f.height * k)), Image.LANCZOS)
    at = ((big - f.width) // 2, (big - f.height) // 2 if part == 1 else big - 24 - f.height)
    glow = Image.new("RGBA", (big, big))
    glow.paste((150, 205, 255, 150), at, f.getchannel("A"))
    pane.alpha_composite(Image.composite(glow.filter(ImageFilter.GaussianBlur(26)), Image.new("RGBA", (big, big)), box))
    on = Image.new("RGBA", (big, big))
    on.paste(f, at, f)
    pane.alpha_composite(Image.composite(on, Image.new("RGBA", (big, big)), box))
    return pane.resize((size, size), Image.LANCZOS)


tile(1024).save(here / "icon.png")
tile(512).save(here.parent / "ui" / "icon.png")
sizes = [256, 128, 64, 48, 32, 24, 20, 16]
all_ = [tile(s, 1 if s > 64 else .5) for s in sizes]           # head and hands only when small, so it stays readable
all_[0].save(here / "icon.ico", sizes=[(s, s) for s in sizes], append_images=all_[1:])
