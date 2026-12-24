#!/usr/bin/env python3
"""Draws the covers of the UI lab (scripts/ui-lab.sh) into the folder given as the argument."""
import math, os, random, shutil, subprocess, sys
MAGICK = ['magick'] if shutil.which('magick') else ['convert']
MONTAGE = ['magick', 'montage'] if shutil.which('magick') else ['montage']

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
S = 640
GRAIN = ('<filter id="g" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="{f}" '
         'numOctaves="2" seed="{s}"/><feColorMatrix values="0 0 0 0 {v} 0 0 0 0 {v} 0 0 0 0 {v} 0 0 0 {a} -{b}"/></filter>'
         '<filter id="soft"><feGaussianBlur stdDeviation="{sd}"/></filter>')


def svg(name, defs, body, grain=0.5, seed=1, sd=18, white=False):
    g = GRAIN.format(f=0.85, s=seed, v=1 if white else 0, a=grain, b=grain * 0.42, sd=sd)
    doc = (f'<svg xmlns="http://www.w3.org/2000/svg" width="{S}" height="{S}" viewBox="0 0 {S} {S}"><defs>{g}{defs}</defs>'
           f'{body}<rect width="{S}" height="{S}" filter="url(#g)"/></svg>')
    p = f'{out}/{name}.svg'
    open(p, 'w').write(doc)
    subprocess.run(['rsvg-convert', '-w', str(S), '-h', str(S), '-o', f'{out}/{name}.png', p], check=True)
    subprocess.run([*MAGICK, f'{out}/{name}.png', '-quality', '90', f'{out}/{name}.jpg'], check=True)
    os.remove(p)
    os.remove(f'{out}/{name}.png')


def lin(i, stops, x2=0, y2=1):
    st = ''.join(f'<stop offset="{o}" stop-color="{c}"/>' for o, c in stops)
    return f'<linearGradient id="{i}" x1="0" y1="0" x2="{x2}" y2="{y2}">{st}</linearGradient>'


def rad(i, stops, cx=.5, cy=.5, r=.6):
    st = ''.join(f'<stop offset="{o}" stop-color="{c}" stop-opacity="{a}"/>' for o, c, a in stops)
    return f'<radialGradient id="{i}" cx="{cx}" cy="{cy}" r="{r}">{st}</radialGradient>'


def bg(fill):
    return f'<rect width="{S}" height="{S}" fill="{fill}"/>'


def txt(x, y, s, size, fill, weight=700, fam='SF Pro Display', anchor='start', sp=0, extra=''):
    return (f'<text x="{x}" y="{y}" font-family="{fam}" font-size="{size}" font-weight="{weight}" fill="{fill}" '
            f'text-anchor="{anchor}" letter-spacing="{sp}" {extra}>{s}</text>')


R = random.Random(7)

# 1 water: low sun on a dark sea
b = bg('url(#a)') + '<circle cx="410" cy="250" r="92" fill="#ffd9a8"/>'
for i in range(26):
    y = 330 + i * 12.5
    w = 210 - abs(i - 6) * 7
    x = 410 + R.uniform(-28, 28)
    b += f'<rect x="{x-w/2:.0f}" y="{y:.0f}" width="{max(w,18):.0f}" height="{3+i*.22:.1f}" rx="3" fill="#ffc78e" opacity="{.85-i*.028:.2f}"/>'
svg('water', lin('a', [(0, '#1d3b63'), (.5, '#e2825c'), (.515, '#153047'), (1, '#050d18')]), b, .5, 3)

# 2 ferry: harbour lights at night
b = bg('url(#a)')
for i in range(34):
    x, y, r = R.uniform(0, S), R.uniform(210, 470), R.uniform(8, 44)
    b += f'<circle cx="{x:.0f}" cy="{y:.0f}" r="{r:.0f}" fill="{R.choice(["#ffb45e","#ff7d54","#58e0d2","#f6f1c9"])}" opacity="{R.uniform(.12,.55):.2f}"/>'
b += '<rect y="440" width="640" height="200" fill="#031115" opacity=".78"/>'
svg('ferry', lin('a', [(0, '#04161d'), (1, '#0d3a43')]), b, .5, 4)

# 3 oda: one letter
svg('oda', '', bg('#d5281e') + '<circle cx="320" cy="320" r="196" fill="none" stroke="#f7e8d4" stroke-width="86"/>'
    + '<rect x="0" y="560" width="640" height="80" fill="#0f0a0a"/>' + txt(32, 612, 'ОДА', 34, '#f7e8d4', 700), .55, 5)

# 4 harbor: ink contour lines on paper
b = bg('#ece6d9')
for k in range(30):
    pts = []
    for x in range(-10, 660, 14):
        y = 90 + k * 17 + 46 * math.sin(x / 92 + k * .21) * math.exp(-((x - 350) / 210) ** 2) * (1.7 - k * .03)
        pts.append(f'{x},{y:.1f}')
    b += f'<polyline points="{" ".join(pts)}" fill="none" stroke="#20304a" stroke-width="2.1" opacity=".86"/>'
svg('harbor', '', b, .35, 6)

# 5 mikro: constructed shapes
b = bg('#efe2c4') + '<rect x="70" y="70" width="250" height="250" fill="#1e2a52"/><circle cx="446" cy="196" r="126" fill="#e2502d"/>'
b += '<path d="M70 570 L320 320 L320 570 Z" fill="#f0b323"/><rect x="320" y="320" width="250" height="250" fill="#2f7f79"/>'
b += '<circle cx="446" cy="446" r="62" fill="#efe2c4"/><rect x="190" y="190" width="130" height="130" fill="#efe2c4"/>'
svg('mikro', '', b, .4, 8)

# 6 quiet hour: soft disc and its shadow
svg('quiet', lin('a', [(0, '#e9b9ae'), (1, '#b7768a')]) + lin('b', [(0, '#fff0e2'), (1, '#f0a58f')]),
    bg('url(#a)') + '<ellipse cx="352" cy="470" rx="190" ry="34" fill="#6d3a51" opacity=".55" filter="url(#soft)"/>'
    + '<circle cx="320" cy="290" r="160" fill="url(#b)"/>', .4, 9)


# portraits: lit silhouettes
def portrait(name, back, body, light, seed, dx=0, hair=None, tilt=0):
    d = rad('bk', [(0, back[0], 1), (1, back[1], 1)], .35, .3, .9) + lin('bo', [(0, body[0]), (1, body[1])], 1, 1)
    d += rad('li', [(0, light, .95), (1, light, 0)], .22, .3, .55)
    x = 320 + dx
    head = f'<g transform="rotate({tilt} {x} 300)"><ellipse cx="{x}" cy="262" rx="104" ry="132" fill="url(#bo)"/>'
    head += f'<path d="M{x-52} 360 h104 v96 h-104 z" fill="url(#bo)"/></g>'
    b = bg('url(#bk)') + (hair or '').replace('X', str(x)) + head
    b += f'<path d="M{x-262} 660 C{x-240} 470 {x-120} 446 {x} 446 S{x+240} 470 {x+262} 660 Z" fill="url(#bo)"/>'
    b += f'<clipPath id="c"><ellipse cx="{x}" cy="262" rx="104" ry="132"/><path d="M{x-262} 660 C{x-240} 470 {x-120} 446 {x} 446 S{x+240} 470 {x+262} 660 Z"/></clipPath>'
    b += f'<rect width="640" height="640" fill="url(#li)" clip-path="url(#c)"/>'
    svg(name, d, b, .6, seed)


portrait('p_vera', ('#f2b98c', '#7d2f35'), ('#40151f', '#14070d'), '#ffd3a1', 11,
         hair='<ellipse cx="X" cy="286" rx="150" ry="190" fill="#1d0a10"/>')
portrait('p_teo', ('#c9d7dd', '#4b6473'), ('#1d2a33', '#080c10'), '#e8f4ff', 12, 24, tilt=5)
portrait('p_juno', ('#6a4bff', '#14062f'), ('#ff5f8f', '#3a0c4c'), '#ffd0f0', 13, -18,
         '<circle cx="X" cy="236" r="150" fill="#1c0733"/>', -4)
portrait('p_kess', ('#e8e4da', '#8f8a7f'), ('#26241f', '#0d0c0a'), '#ffffff', 14, 10)
portrait('p_mint', ('#a7ead2', '#1f6b62'), ('#0f3b38', '#041514'), '#e9fff7', 15, 0,
         '<path d="MX 90 C520 96 500 430 470 520 H170 C150 430 120 96 X 90 Z" fill="#062523"/>')
portrait('p_ode', ('#ff8a5c', '#a11a1a'), ('#2a0606', '#100202'), '#ffc09a', 16, -8, tilt=-3)

# 8 stripes
b = bg('#f4f2ec')
for i in range(17):
    b += f'<path d="M{-80+i*46} 0 C{60+i*46} 200 {-190+i*46} 420 {-30+i*46} 640 h23 C{-167+i*46} 420 {83+i*46} 200 {-57+i*46} 0 Z" fill="#111"/>'
svg('stripes', '', b, .3, 17)

# 9 santa marea
b = bg('url(#a)') + '<circle cx="320" cy="330" r="150" fill="#fff0b8"/>'
for i in range(7):
    b += f'<rect x="150" y="{348+i*20}" width="340" height="{4+i*2}" fill="url(#a)"/>'
b += '<path d="M0 470 Q160 420 320 470 T640 470 V640 H0 Z" fill="#7a1f5c"/><path d="M0 530 Q160 480 320 530 T640 530 V640 H0 Z" fill="#3c0f47"/>'
svg('marea', lin('a', [(0, '#ff5d6c'), (.6, '#ffa24d'), (1, '#ffd36b')]), b, .45, 18)

# 10 low tide radio
b = bg('#0f3a2c')
for i in range(11):
    b += f'<circle cx="120" cy="520" r="{50+i*52}" fill="none" stroke="#c9f26a" stroke-width="{13-i*.9:.1f}" opacity="{1-i*.075:.2f}"/>'
svg('radio', '', b + '<circle cx="120" cy="520" r="24" fill="#c9f26a"/>', .5, 19)

# 11 mint and salt
b = bg('url(#a)')
for i in range(44):
    x, y, r, a = R.uniform(30, 610), R.uniform(30, 610), R.uniform(12, 60), R.uniform(0, 90)
    b += f'<rect x="{x:.0f}" y="{y:.0f}" width="{r:.0f}" height="{r:.0f}" transform="rotate({a:.0f} {x:.0f} {y:.0f})" fill="#fff" opacity="{R.uniform(.12,.6):.2f}"/>'
svg('mint', lin('a', [(0, '#c4f1df'), (1, '#4fb99a')], 1, 1), b, .3, 20)

# 12 rain shelter
b = bg('url(#a)')
for i in range(120):
    x, y, l = R.uniform(-40, 660), R.uniform(-60, 640), R.uniform(30, 120)
    b += f'<line x1="{x:.0f}" y1="{y:.0f}" x2="{x-l*.22:.0f}" y2="{y+l:.0f}" stroke="#a9bdf5" stroke-width="2" opacity="{R.uniform(.15,.6):.2f}"/>'
b += '<path d="M150 390 A170 170 0 0 1 490 390 Z" fill="#e6404a"/><rect x="316" y="390" width="8" height="120" fill="#f3e9df"/>'
svg('rain', lin('a', [(0, '#1b2357'), (1, '#0a0d24')]), b, .5, 21)

# 13 glass arcade
b = bg('#0c0a1c')
cols = ['#ff5470', '#ffb84d', '#35d0ba', '#5c7cfa', '#c77dff', '#f7f3d6']
pts = [[(x * 107 + R.uniform(-30, 30) if 0 < x < 6 else x * 107, y * 107 + R.uniform(-30, 30) if 0 < y < 6 else y * 107)
        for x in range(7)] for y in range(7)]
for y in range(6):
    for x in range(6):
        a_, b_, c_, d_ = pts[y][x], pts[y][x + 1], pts[y + 1][x + 1], pts[y + 1][x]
        for tri in ((a_, b_, c_), (a_, c_, d_)):
            p = ' '.join(f'{u:.0f},{v:.0f}' for u, v in tri)
            b += f'<polygon points="{p}" fill="{R.choice(cols)}" opacity="{R.uniform(.45,.98):.2f}" stroke="#0c0a1c" stroke-width="7"/>'
svg('arcade', '', b, .4, 22)

# 14 ochre hills
b = bg('url(#a)')
for i, c in enumerate(['#d99a4a', '#b8702f', '#85481f', '#4b2814', '#22120b']):
    y = 270 + i * 76
    b += f'<path d="M0 {y+30} C140 {y-70+i*9} 260 {y+80} 400 {y} S600 {y-40} 640 {y+20} V640 H0 Z" fill="{c}"/>'
svg('hills', lin('a', [(0, '#f3dcae'), (1, '#e7b36a')]), b + '<circle cx="486" cy="150" r="46" fill="#fff6df"/>', .5, 23)

# 15 white room
svg('room', lin('a', [(0, '#dfe3e8'), (1, '#9aa4b1')]) + lin('b', [(0, '#ffffff'), (1, '#c2cad4')]),
    bg('url(#a)') + '<rect x="190" y="120" width="260" height="400" fill="url(#b)"/><path d="M190 520 L70 640 H570 L450 520 Z" fill="#f8fafc" opacity=".75"/>'
    + '<circle cx="410" cy="330" r="9" fill="#38424f"/>', .35, 24)

# 16 violet tower
b = bg('url(#a)')
for i in range(9):
    b += f'<rect x="{70+i*56}" y="{430-abs(4-i)*-38-190}" width="38" height="500" rx="19" fill="#efe4ff" opacity="{.28+.08*(4-abs(4-i)):.2f}"/>'
svg('towers', lin('a', [(0, '#3a1c71'), (1, '#120726')]), b, .5, 25)

# 17 lime field
svg('lime', '', bg('#d6ef3b') + txt(34, 330, 'LOOP', 236, '#101010', 800, sp=-12) + txt(34, 540, 'LOOP', 236, '#101010', 800, sp=-12, extra='opacity=".16"'), .35, 26)

# 18 deep red room
svg('ember', rad('a', [(0, '#ff6a3d', 1), (.5, '#8c1220', 1), (1, '#16030a', 1)], .5, .8, .85), bg('url(#a)')
    + '<rect x="284" y="250" width="72" height="300" rx="36" fill="#ffe0c2" opacity=".92" filter="url(#soft)"/>', .6, 27)

# 19 podcast: speech
svg('pod_city', '', bg('#1f4bd8') + '<rect x="90" y="120" width="360" height="240" rx="60" fill="#fdf4e3"/><path d="M170 350 v90 l90 -90 z" fill="#fdf4e3"/>'
    + '<rect x="250" y="330" width="300" height="190" rx="56" fill="#ff9a3c"/><path d="M470 510 v70 l-70 -70 z" fill="#ff9a3c"/>', .35, 28)
svg('pod_slow', '', bg('#f3ead8') + '<circle cx="320" cy="300" r="170" fill="#143d33"/><rect x="306" y="170" width="28" height="140" rx="14" fill="#f3ead8"/>'
    + '<rect x="306" y="286" width="120" height="28" rx="14" fill="#f3ead8"/>' + txt(320, 570, 'медленно', 62, '#143d33', 700, anchor='middle'), .35, 29)
svg('book', lin('a', [(0, '#24344d'), (1, '#0c1420')]), bg('url(#a)') + '<rect x="120" y="90" width="400" height="460" fill="#e9dfc7"/>'
    + '<path d="M120 420 L260 280 L360 370 L430 310 L520 400 V550 H120 Z" fill="#39546e"/><circle cx="410" cy="200" r="42" fill="#d56b3d"/>', .4, 30)
svg('avatar', lin('a', [(0, '#90a7ff'), (1, '#33206e')], 1, 1), bg('url(#a)') + '<circle cx="320" cy="250" r="110" fill="#fff" opacity=".92"/><path d="M90 640 C100 450 220 400 320 400 S540 450 550 640 Z" fill="#fff" opacity=".92"/>', .3, 31)

# labels printed into the corners, like the covers Spotify makes for its own mixes
svg('badge', rad('a', [(0, '#4a4a52', 1), (1, '#0b0b0d', 1)], .5, .4, .7), bg('url(#a)') + txt(320, 350, 'MIXTAPE', 110, '#e9e9ee', 800, anchor='middle')
    + '<circle cx="52" cy="52" r="26" fill="#d4f53c"/><rect x="0" y="524" width="272" height="116" fill="#d4f53c"/><rect x="430" y="524" width="210" height="116" fill="#d4f53c"/>'
    + txt(26, 606, 'Daily Mix', 54, '#101010', 700) + txt(612, 606, '05', 84, '#101010', 800, anchor='end'), .2, 32)


# playlist mosaics
def mosaic(name, a):
    subprocess.run([*MONTAGE, *[f'{out}/{x}.jpg' for x in a], '-tile', '2x2', '-geometry', '320x320+0+0', '-quality', '90', f'{out}/{name}.jpg'], check=True)


mosaic('m_road', ['hills', 'ferry', 'water', 'stripes'])
mosaic('m_gym', ['lime', 'arcade', 'ember', 'oda'])
mosaic('m_rain', ['rain', 'room', 'harbor', 'ferry'])
mosaic('m_kitchen', ['marea', 'mikro', 'mint', 'quiet'])
mosaic('m_late', ['towers', 'ember', 'p_juno', 'ferry'])
print(len(os.listdir(out)), 'covers')
