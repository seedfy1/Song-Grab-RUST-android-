#!/usr/bin/env python3
"""按 main.js MICA_CSS:1796-1802 的云母档 token 生成 NSIS MUI2 位图。
header 150x57 / sidebar 164x314，24-bit BMP，UTF-8 源码无关。"""
from PIL import Image, ImageDraw
import random, os, json

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, 'nsis')
os.makedirs(OUT, exist_ok=True)


def rgb(hex_color):
    h = hex_color.lstrip('#')
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))


with open(os.path.join(ROOT, 'mica-tokens.json'), encoding='utf-8') as f:
    TOKENS = json.load(f)
# 单一事实源：配色取自 mica-tokens.json（其来源是 main.js MICA_CSS）
BASE = rgb(TOKENS['light']['base'])          # --mica-base
ALT = rgb(TOKENS['light']['base_alt'])       # --mica-base-alt
LINE = rgb(TOKENS['light']['neutral'])      # --mica-neutral / --mica-line 近似
ACCENT = (0xC6, 0xD0, 0xDC)                 # 与深色档文本色同源，用于细描边（主题化边缘光）


def gradient(w, h, seed):
    rnd = random.Random(seed)
    img = Image.new('RGB', (w, h), BASE)
    d = ImageDraw.Draw(img)
    # 垂直渐变 BASE -> ALT（Mica 不透明基层 + 壁纸色调的近似）
    for y in range(h):
        t = y / max(1, h - 1)
        c = tuple(int(BASE[k] * (1 - t) + ALT[k] * t) for k in range(3))
        d.line([(0, y), (w, y)], fill=c)
    # 极轻噪点（对应 --acrylic-noise 的 feTurbulence 观感，不追求像素级一致）
    for _ in range(w * h // 14):
        x, y = rnd.randrange(w), rnd.randrange(h)
        p = img.getpixel((x, y))
        q = max(-3, min(3, rnd.choice([-2, -1, 1, 2])))
        img.putpixel((x, y), tuple(max(0, min(255, v + q)) for v in p))
    # 细线 / 边缘光：底部 1px 亮线 + 左侧 1px 描边
    d.line([(0, h - 1), (w, h - 1)], fill=LINE)
    d.line([(0, 0), (0, h - 1)], fill=ACCENT)
    return img


for name, size, seed in [('mica-header.bmp', (150, 57), 20261227),
                         ('mica-sidebar.bmp', (164, 314), 20261227)]:
    p = os.path.join(OUT, name)
    gradient(*size, seed).save(p, 'BMP')
    print(name, size, os.path.getsize(p), 'B')
