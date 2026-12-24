# Draws the original background art of the Koldify layout.
import math, random
from PIL import Image, ImageDraw, ImageFilter
random.seed(7)
OUT = "assets/koldify/"

def sky(w, h):
    g = Image.new("RGB", (1, h))
    for y in range(h):
        t = y / h
        g.putpixel((0, y), (int(14 + 18 * t), int(6 + 5 * t), int(28 + 34 * t)))
    return g.resize((w, h)).convert("RGBA")

def layer(img, draw, blur=0):
    l = Image.new("RGBA", img.size)
    draw(ImageDraw.Draw(l))
    img.alpha_composite(l.filter(ImageFilter.GaussianBlur(blur)) if blur else l)

def clouds(img, cx, cy, sx, sy, color, n=90):
    def d(p):
        for _ in range(n):
            x, y, r = random.gauss(cx, sx), random.gauss(cy, sy), random.uniform(sy * .4, sy * 1.3)
            p.ellipse((x - r, y - r, x + r, y + r), fill=color)
    layer(img, d, 9)

def moon(img, x, y, r):
    layer(img, lambda p: p.ellipse((x - r * 1.5, y - r * 1.5, x + r * 1.5, y + r * 1.5), fill=(150, 80, 255, 90)), r * .5)
    layer(img, lambda p: p.ellipse((x - r, y - r, x + r, y + r), fill=(176, 130, 240, 235)), 2)
    clouds(img, x - r, y + r * .5, r * .7, r * .16, (40, 16, 75, 60), 40)

def torii(img, x, y, s, color=(9, 3, 18, 255)):
    def d(p):
        for dx in (-.62, .5):
            p.rectangle((x + dx * s, y, x + (dx + .12) * s, y + 1.5 * s), fill=color)
        p.polygon([(x - s * 1.05, y - .16 * s), (x, y - .06 * s), (x + s * 1.05, y - .16 * s), (x + s * .95, y + .06 * s), (x - s * .95, y + .06 * s)], fill=color)
        p.rectangle((x - .8 * s, y + .3 * s, x + .8 * s, y + .41 * s), fill=color)
        p.rectangle((x - .05 * s, y, x + .05 * s, y + .3 * s), fill=color)
    layer(img, d, 1)

def chain(img, a, b, s):
    n = int(math.dist(a, b) / (s * 1.3))
    ang = math.degrees(math.atan2(b[1] - a[1], b[0] - a[0]))
    for i in range(n):
        l = Image.new("RGBA", (int(s * 2.6),) * 2)
        h = s * (.55 if i % 2 else .22)
        ImageDraw.Draw(l).rounded_rectangle((s * .3, s * 1.3 - h, s * 2.3, s * 1.3 + h), h, outline=(105, 70, 160, 200), width=max(3, int(s * .2)))
        l = l.rotate(-ang, resample=Image.BICUBIC)
        t = i / n
        img.alpha_composite(l, (int(a[0] + (b[0] - a[0]) * t - s), int(a[1] + (b[1] - a[1]) * t - s)))

def star(img, x, y, r, turn, color):
    pts = [(x + (r if i % 2 == 0 else r * .25) * math.cos(turn + i * math.pi / 4), y + (r if i % 2 == 0 else r * .25) * math.sin(turn + i * math.pi / 4)) for i in range(8)]
    layer(img, lambda p: (p.polygon(pts, fill=color), p.ellipse((x - r * .13, y - r * .13, x + r * .13, y + r * .13), fill=(20, 8, 40, 255))), 1)

def petals(img, n):
    def d(p):
        for _ in range(n):
            x, y, r = random.uniform(0, img.width), random.uniform(0, img.height), random.uniform(1.5, 5)
            p.ellipse((x - r, y - r * .55, x + r, y + r * .55), fill=(190, 140, 255, random.randint(40, 150)))
    layer(img, d)

def ridge(img, base, amp, color):
    pts = [(x, base + math.sin(x * .011) * amp * .5 + random.uniform(-amp, amp) * .35) for x in range(0, img.width + 40, 40)]
    layer(img, lambda p: p.polygon([(0, img.height)] + pts + [(img.width, img.height)], fill=color), 1)

def save(img, name):
    img.convert("RGB").save(OUT + name + ".jpg", quality=86)

w = sky(1600, 1000)
moon(w, 1120, 150, 120)
for c in [(120, 150, 150, 60), (1500, 420, 130, 90), (60, 800, 180, 90), (800, 990, 500, 80)]:
    clouds(w, c[0], c[1], c[2], c[3] * .6, (112, 58, 190, 26))
chain(w, (760, -20), (1180, 260), 22)
chain(w, (1620, 120), (1300, -30), 18)
ridge(w, 900, 60, (28, 11, 52, 220))
ridge(w, 960, 45, (14, 5, 28, 255))
torii(w, 1450, 800, 110)
petals(w, 170)
save(w, "wall")

h = sky(1400, 520)
moon(h, 1010, 210, 150)
clouds(h, 1250, 380, 160, 45, (125, 66, 205, 34))
clouds(h, 620, 450, 220, 40, (100, 50, 175, 30))
ridge(h, 430, 50, (30, 11, 56, 235))
torii(h, 1010, 250, 170)
ridge(h, 500, 25, (10, 3, 20, 255))
chain(h, (1140, -20), (1420, 190), 20)
star(h, 1270, 320, 48, .4, (139, 92, 205, 255))
petals(h, 120)
save(h, "hero")

s = sky(400, 600)
moon(s, 290, 170, 62)
clouds(s, 80, 330, 90, 30, (120, 62, 200, 34))
ridge(s, 470, 30, (33, 13, 62, 240))
torii(s, 270, 380, 80)
ridge(s, 530, 20, (10, 3, 20, 255))
star(s, 95, 190, 62, .25, (134, 88, 200, 255))
petals(s, 60)
# fades into the sidebar above
a = Image.new("L", (1, 600))
for y in range(600):
    a.putpixel((0, y), min(255, int(y * 1.5)))
s.putalpha(a.resize((400, 600)))
s.save(OUT + "sidebar.png", optimize=True)
