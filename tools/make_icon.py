"""Genera res/ectocrono.ico (fantasma con cronómetro). Uso: python tools/make_icon.py"""
from pathlib import Path
from PIL import Image, ImageDraw

S = 1024  # se dibuja grande y se reduce para que quede suave
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)

# fondo: círculo violeta con borde más claro
d.ellipse((24, 24, S - 24, S - 24), fill=(74, 52, 196, 255))
d.ellipse((24, 24, S - 24, S - 24), outline=(150, 128, 255, 255), width=36)

# fantasma blanco
gx0, gx1, top, bottom = 250, 774, 190, 820
r = (gx1 - gx0) // 2
d.ellipse((gx0, top, gx1, top + 2 * r), fill="white")
d.rectangle((gx0, top + r, gx1, bottom - 60), fill="white")
bumps = 4
bw = (gx1 - gx0) / bumps
for i in range(bumps):
    x0 = gx0 + i * bw
    d.ellipse((x0, bottom - 130, x0 + bw, bottom), fill="white")
for i in range(bumps - 1):  # huecos entre ondas
    cx = gx0 + (i + 1) * bw
    d.ellipse((cx - bw * 0.32, bottom - 70, cx + bw * 0.32, bottom + 40), fill=(0, 0, 0, 0))

# ojos
for ex in (405, 619):
    d.ellipse((ex - 52, 400, ex + 52, 530), fill=(40, 28, 110, 255))

# boca = esfera de reloj pequeña con manecillas
cx, cy, rr = 512, 640, 70
d.ellipse((cx - rr, cy - rr, cx + rr, cy + rr), fill=(40, 28, 110, 255))
d.line((cx, cy, cx, cy - 48), fill="white", width=18)
d.line((cx, cy, cx + 38, cy), fill="white", width=18)

out = Path(__file__).resolve().parent.parent / "res" / "ectocrono.ico"
out.parent.mkdir(exist_ok=True)
sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
img.resize((256, 256), Image.LANCZOS).save(out, sizes=[(s, s) for s in sizes])
img.resize((512, 512), Image.LANCZOS).save(out.with_name("ectocrono.png"))
print("ok", out)

# Ícono en bruto (RGBA 64x64) para la ventana de configuración.
small = img.resize((64, 64), Image.LANCZOS)
out.with_name("icon64.rgba").write_bytes(small.tobytes())
