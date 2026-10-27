# Draws the Togeda Bridge icon (an arch bridge on a squircle in the DAW purple)
# and writes src/mac/AppIcon.icns and src/win/AppIcon.ico. Needs Pillow.
#   python3 bridge/tools/make-icon.py
from PIL import Image, ImageDraw
S = 4096  # 4x 1024, downsampled for smooth edges
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
# macOS grid: 824/1024 body, centred
m = S * 100 // 1024
body = (m, m, S - m, S - m)
r = S * 185 // 1024
grad = Image.new("RGBA", (S, S))
top, bot = (118, 120, 237), (61, 52, 139)  # Leo's palette #7678ed -> #3d348b
gd = ImageDraw.Draw(grad)
for y in range(S):
    t = y / S
    gd.line([(0, y), (S, y)], fill=tuple(int(a + (b - a) * t) for a, b in zip(top, bot)) + (255,))
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle(body, r, fill=255)
img.paste(grad, (0, 0), mask)
d = ImageDraw.Draw(img)
w = S * 56 // 1024  # stroke
white = (255, 255, 255, 255)
cx = S // 2
deck = S * 610 // 1024
left, right = S * 270 // 1024, S * 754 // 1024
# the arch: half an ellipse above the deck
arch = (left, S * 360 // 1024, right, deck + (deck - S * 360 // 1024))
# deck
d.rounded_rectangle((S * 220 // 1024, deck - w // 2, S * 804 // 1024, deck + w // 2), w // 2, fill=white)
# hangers from the arch down to the deck
import math
a0, b0 = (arch[2] - arch[0]) / 2, (arch[3] - arch[1]) / 2
for x in (-0.5, 0.0, 0.5):
    px = cx + x * a0
    py = deck - b0 * math.sqrt(1 - x * x) + w // 2  # under the arch, drawn next
    d.line([(px, py), (px, deck)], fill=white, width=w * 2 // 3)
d.arc(arch, 180, 360, fill=white, width=w)
# pillars below the deck
for px in (left + w // 2, right - w // 2):
    d.rounded_rectangle((px - w // 2, deck, px + w // 2, S * 720 // 1024), w // 2, fill=white)
icon = img.resize((1024, 1024), Image.LANCZOS)
import os
here = os.path.dirname(os.path.abspath(__file__))
icon.save(os.path.join(here, "../src/mac/AppIcon.icns"), sizes=[(16, 16), (32, 32), (64, 64), (128, 128), (256, 256), (512, 512), (1024, 1024)])
# Windows: full-bleed is the norm there, but the same picture reads fine
icon.save(os.path.join(here, "../src/win/AppIcon.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
