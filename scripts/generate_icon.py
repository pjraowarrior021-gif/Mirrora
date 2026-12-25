"""Generate the MIRRORA source icon (no external assets required)."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

SIZE = 1024
SCALE = 2
S = SIZE * SCALE
out = Path(__file__).resolve().parents[1] / "apps" / "desktop" / "src-tauri" / "icons" / "source.png"
out.parent.mkdir(parents=True, exist_ok=True)

# Diagonal electric-violet to signal-blue gradient inside a squircle.
grad = Image.new("RGBA", (S, S), (0, 0, 0, 0))
gd = ImageDraw.Draw(grad)
for y in range(S):
    for_x = y / S
    # primary interpolation violet (#7c5cff) -> blue (#3b82f6)
    r = int(124 + (59 - 124) * for_x)
    g = int(92 + (130 - 92) * for_x)
    b = int(255 + (246 - 255) * for_x)
    gd.line([(0, y), (S, y)], fill=(r, g, b, 255))

mask = Image.new("L", (S, S), 0)
md = ImageDraw.Draw(mask)
pad = 92 * SCALE
md.rounded_rectangle([pad, pad, S - pad, S - pad], radius=190 * SCALE, fill=255)
icon = Image.new("RGBA", (S, S), (0, 0, 0, 0))
icon.paste(grad, (0, 0), mask)

# Soft top-left highlight
hi = Image.new("RGBA", (S, S), (0, 0, 0, 0))
hd = ImageDraw.Draw(hi)
hd.ellipse([-S * 0.25, -S * 0.45, S * 0.9, S * 0.55], fill=(255, 255, 255, 42))
hi = hi.filter(ImageFilter.GaussianBlur(70 * SCALE))
icon = Image.alpha_composite(icon, Image.composite(hi, Image.new("RGBA", (S, S), (0, 0, 0, 0)), mask))

# Mark: two mirrored signal arcs above a core, suggesting a screen and a broadcast.
d = ImageDraw.Draw(icon)
cx, cy = S // 2, int(S * 0.53)
white = (255, 255, 255, 248)

def arc_ring(radius: int, width: int, start: int, end: int, alpha: int = 248):
    layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ld = ImageDraw.Draw(layer)
    ld.arc([cx - radius, cy - radius, cx + radius, cy + radius], start=start, end=end, fill=(255, 255, 255, alpha), width=width)
    return layer

# Outer broadcast brackets
icon = Image.alpha_composite(icon, arc_ring(int(S * 0.285), 62 * SCALE, 205, 335))
icon = Image.alpha_composite(icon, arc_ring(int(S * 0.285), 62 * SCALE, 25, 155))
# Inner echo brackets
icon = Image.alpha_composite(icon, arc_ring(int(S * 0.19), 54 * SCALE, 205, 335, 210))
icon = Image.alpha_composite(icon, arc_ring(int(S * 0.19), 54 * SCALE, 25, 155, 210))

d = ImageDraw.Draw(icon)
# Device core (rounded square)
core_w, core_h = int(S * 0.25), int(S * 0.165)
d.rounded_rectangle([cx - core_w // 2, cy - core_h // 2 + 24 * SCALE, cx + core_w // 2, cy + core_h // 2 + 24 * SCALE], radius=34 * SCALE, fill=white)
# Core cutout line
d.rounded_rectangle([cx - core_w // 2 + 44 * SCALE, cy - core_h // 2 + 72 * SCALE, cx + core_w // 2 - 44 * SCALE, cy - core_h // 2 + 96 * SCALE], radius=12 * SCALE, fill=(93, 101, 250, 255))

# Inner shadow for depth at the bottom of the tile
shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
sd = ImageDraw.Draw(shadow)
sd.rectangle([0, int(S * 0.62), S, S], fill=(10, 10, 30, 35))
shadow = shadow.filter(ImageFilter.GaussianBlur(50 * SCALE))
shadow = Image.composite(shadow, Image.new("RGBA", (S, S), (0, 0, 0, 0)), mask)
icon = Image.alpha_composite(icon, shadow)

icon = icon.resize((SIZE, SIZE), Image.LANCZOS)
icon.save(out)
print(out)
