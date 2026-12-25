#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Lays the pictures of the tour beside each other: sheet.py <pictures> <sheets>. One sheet a page. It needs Pillow."""

import collections
import pathlib
import sys
from PIL import Image, ImageDraw

here, to = map(pathlib.Path, sys.argv[1:3])
to.mkdir(parents=True, exist_ok=True)
pages = collections.defaultdict(dict)
for file in sorted(here.glob("*.png")):
    page, size = file.stem.rsplit("-", 1)
    pages[page][size] = file
HIGH = 620
for page, sizes in pages.items():
    shown = [(s, Image.open(sizes[s]).convert("RGB")) for s in ("phone", "computer", "tv", "wide") if s in sizes]
    shown = [(s, i.resize((round(i.width * HIGH / i.height), HIGH), Image.LANCZOS)) for s, i in shown]
    rows = [shown[:2], shown[2:]]
    wide = max(sum(i.width + 16 for _, i in row) for row in rows)
    sheet = Image.new("RGB", (wide + 16, 16 + sum(HIGH + 16 for row in rows if row)), "#808080")
    y = 16
    for row in filter(None, rows):
        x = 16
        for _, image in row:
            sheet.paste(image, (x, y))
            x += image.width + 16
        y += HIGH + 16
    sheet.save(to / f"{page}.jpg", quality=88)
