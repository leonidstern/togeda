# Draws the Togeda Bridge icon ("Slab": a solid deck with a round arch cut out
# underneath, white on a near-black squircle) and writes src/mac/AppIcon.icns
# and src/win/AppIcon.ico. The menu-bar and tray icons draw the same mark in
# code (mac/App.mm setIcon, win/App.cpp makeIcon). The same mark is Togeda's
# logo and favicon: this also writes web/public/favicon.ico and the
# apple-touch-icon.png files (the SVG favicons are drawn by hand, same shape).
# Needs Pillow.
#   python3 bridge/tools/make-icon.py
import os
from PIL import Image, ImageDraw

S = 4096  # 4x 1024, downsampled for smooth edges
body_color = (14, 14, 15, 255)
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
# macOS grid: 824/1024 body, centred
m = S * 100 // 1024
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle((m, m, S - m, S - m), S * 185 // 1024, fill=255)
img.paste(Image.new("RGBA", (S, S), body_color), (0, 0), mask)

# The mark, in a 440/1024 box in the middle
box = S * 440 // 1024
o = (S - box) / 2
P = lambda x, y: (o + x * box, o + y * box)
d = ImageDraw.Draw(img)
d.rectangle([P(0.0, 0.22), P(1.0, 0.80)], fill=(255, 255, 255, 255))
d.ellipse([P(0.22, 0.42), P(0.78, 0.98)], fill=body_color)
# the ellipse's lower half spills below the deck: put the body back there
d.rectangle([P(0.0, 0.80), P(1.0, 1.0)], fill=body_color)

icon = img.resize((1024, 1024), Image.LANCZOS)
here = os.path.dirname(os.path.abspath(__file__))
icon.save(os.path.join(here, "../src/mac/AppIcon.icns"), sizes=[(16, 16), (32, 32), (64, 64), (128, 128), (256, 256), (512, 512), (1024, 1024)])
# Windows: full-bleed is the norm there, but the same picture reads fine
icon.save(os.path.join(here, "../src/win/AppIcon.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])

def tile(size, radius):
    """The mark on a dark tile, as the browser favicons draw it (favicon.svg)."""
    T = size * 8
    im = Image.new("RGBA", (T, T), (0, 0, 0, 0))
    td = ImageDraw.Draw(im)
    td.rounded_rectangle((0, 0, T - 1, T - 1), T * radius, fill=body_color)
    b, o = T * 20 / 32, T * 6 / 32
    Q = lambda x, y: (o + x * b, o + y * b)
    td.rectangle([Q(0.0, 0.22), Q(1.0, 0.80)], fill=(255, 255, 255, 255))
    td.ellipse([Q(0.22, 0.42), Q(0.78, 0.98)], fill=body_color)
    td.rectangle([Q(0.0, 0.80), Q(1.0, 1.0)], fill=body_color)
    return im.resize((size, size), Image.LANCZOS)

root = os.path.join(here, "../..")
tile(256, 7 / 32).save(os.path.join(root, "web/public/favicon.ico"), sizes=[(16, 16), (32, 32), (48, 48)])
# iOS rounds the corners itself
for d in ("web/public", "docs/site"):
    tile(180, 0).save(os.path.join(root, d, "apple-touch-icon.png"))
