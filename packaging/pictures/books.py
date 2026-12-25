#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Makes a shelf of made-up books to look at the app with: books.py <folder>. It needs Pillow.

Every title, name and word is made up, and every cover is drawn here from circles and lines."""

import io
import pathlib
import random
import sys
import zipfile
from PIL import Image, ImageDraw, ImageFont

BOOKS = [
    # Title, author, series, number, ground, two colours, drawing
    ("The Lamp at Low Water", "Ines Aldermoor", "The Tideway", 1, "#12324a", "#f2b84b", "#e8e2d0", "sun"),
    ("The Bell Under the Bay", "Ines Aldermoor", "The Tideway", 2, "#0f4c4a", "#e9704f", "#dfe9e2", "waves"),
    ("A Harbor for Winter", "Ines Aldermoor", "The Tideway", 3, "#39435e", "#cfe3f2", "#f4f1e8", "hills"),
    ("Small Repairs", "Tobias Wrenfield", "", 0, "#f0e6d2", "#c8452e", "#22304a", "squares"),
    ("Notes on a Quiet Orchard", "Mara Quillfeather", "", 0, "#e4ecd6", "#5d8a45", "#b8502f", "trees"),
    ("The Cartographer's Apprentice and the Very Long Way Home", "Osric Penhallow-Dunmere", "", 0, "#5a2438", "#f0a66b", "#f7e9d7", "lines"),
    ("Moth Season", "Lune Harrowgate", "", 0, "#201c33", "#b69cf0", "#f3d9a4", "moon"),
    ("What the Kiln Remembers", "Tobias Wrenfield", "", 0, "#a8432a", "#f6d7a8", "#2b1a16", "sun"),
]
WORDS = """The tide went out before anyone in the village was awake, and it took the little boats with it as far as their ropes
allowed. Wren counted them from the window: seven, and the one with the green stripe that nobody would own to. On the sill the
lamp was still burning, though the morning had no use for it, and she let it burn a while longer because putting it out felt like
an answer. Downstairs a kettle began its slow complaint. Somebody had left a map on the table, folded the wrong way, with a ring of
tea around the only island on it. She turned it over twice and could not find where the road began.""".split()


def drawing(d, kind, w, h, a, b, r):
    if kind == "sun":
        d.ellipse((w * .2, h * .3, w * .8, h * .3 + w * .6), fill=a)
        for n in range(6):
            y = h * (.58 + n * .05)
            d.rectangle((0, y, w, y + 5 + n * 3), fill=b)
    elif kind == "waves":
        for n in range(7):
            for x in range(-1, 5):
                y = h * (.4 + n * .08)
                d.arc((w * x / 4 + n % 2 * w / 8, y, w * (x + 1) / 4 + n % 2 * w / 8, y + w / 4), 180, 360, fill=a if n == 2 else b, width=9)
    elif kind == "hills":
        for n, c in enumerate([b, a, b, a]):
            y = h * (.45 + n * .13)
            d.polygon([(0, h), (0, y + 60)] + [(w * x / 6, y + r.randint(-50, 60)) for x in range(1, 6)] + [(w, y), (w, h)], fill=c)
    elif kind == "squares":
        for x in range(4):
            for y in range(5):
                at = (w * .14 + x * w * .18, h * .36 + y * w * .18)
                d.rectangle((*at, at[0] + w * .15, at[1] + w * .15), fill=a if (x, y) == (2, 3) else b)
    elif kind == "trees":
        for x in range(5):
            for y in range(4):
                cx, cy = w * (.16 + x * .17), h * (.42 + y * .13)
                d.line((cx, cy, cx, cy + 52), fill=b, width=6)
                d.ellipse((cx - 32, cy - 38, cx + 32, cy + 26), fill=a)
    elif kind == "lines":
        for n in range(16):
            d.line((w * .1, h * .4 + n * 28, w * (.3 + .6 * r.random()), h * .4 + n * 28), fill=a if n % 4 else b, width=8)
    else:
        d.ellipse((w * .22, h * .36, w * .78, h * .36 + w * .56), fill=b)
        d.ellipse((w * .36, h * .33, w * .9, h * .33 + w * .54), fill=d._image.getpixel((2, 2)))
        for n in range(30):
            x, y = r.randint(0, w), r.randint(int(h * .3), h)
            d.ellipse((x, y, x + 5, y + 5), fill=a)


def cover(title, author, ground, a, b, kind):
    w, h = 600, 900
    image = Image.new("RGB", (w, h), ground)
    d = ImageDraw.Draw(image)
    drawing(d, kind, w, h, a, b, random.Random(title))
    big, small = ImageFont.load_default(50), ImageFont.load_default(28)
    line, y = "", 54
    for word in title.split() + [None]:
        if word is None or d.textlength(f"{line} {word}", big) > w - 100:
            d.text((50, y), line, b, big)
            line, y = word or "", y + 58
        else:
            line = f"{line} {word}".strip()
    d.text((50, h - 70), author, b, small)
    out = io.BytesIO()
    image.save(out, "JPEG", quality=90)
    return out.getvalue()


def words(r, n):
    start = r.randrange(len(WORDS))
    text = " ".join((WORDS * 8)[start:start + n]).rstrip(".,:")
    return text[0].upper() + text[1:] + "."


def epub(to, title, author, series, number, picture):
    r = random.Random(title)
    names = ["The Green Stripe", "A Map Folded Wrong", "Seven Ropes", "The Only Island", "Kettle Weather", "Where the Road Began"]
    with zipfile.ZipFile(to, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr(zipfile.ZipInfo("mimetype"), "application/epub+zip")
        z.writestr("META-INF/container.xml", '<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>')
        meta = f'<meta name="calibre:series" content="{series}"/><meta name="calibre:series_index" content="{number}"/>' if series else ""
        art = '<item id="art" href="cover.jpg" media-type="image/jpeg" properties="cover-image"/>' if picture else ""
        items = "".join(f'<item id="c{n}" href="c{n}.xhtml" media-type="application/xhtml+xml"/>' for n in range(6))
        spine = "".join(f'<itemref idref="c{n}"/>' for n in range(6))
        z.writestr("book.opf", f'<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="i"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="i">made-up:{title}</dc:identifier><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator><dc:language>en</dc:language><meta name="cover" content="art"/>{meta}</metadata><manifest>{art}<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>{items}</manifest><spine>{spine}</spine></package>')
        nav = "".join(f'<li><a href="c{n}.xhtml">{name}</a></li>' for n, name in enumerate(names))
        z.writestr("nav.xhtml", f'<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head><body><nav epub:type="toc"><ol>{nav}</ol></nav></body></html>')
        if picture:
            z.writestr("cover.jpg", picture)
        for n, name in enumerate(names):
            body = "".join(f"<p>{words(r, r.randint(35, 95))}</p>" for _ in range(22))
            z.writestr(f"c{n}.xhtml", f'<html xmlns="http://www.w3.org/1999/xhtml"><head><title>{name}</title></head><body><h1>{name}</h1>{body}</body></html>')


def pdf(to, title, author, pages, locked=False):
    r = random.Random(title)
    objects = ["<</Type/Catalog/Pages 2 0 R>>", None, "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>", f"<</Title({title})/Author({author})>>"]
    kids = []
    for p in range(pages):
        lines = [f"BT /F 24 Tf 60 720 Td ({title}) Tj ET" if p == 0 else f"BT /F 16 Tf 60 720 Td (Part {p + 1}) Tj ET"]
        for n in range(30):
            lines.append(f"BT /F 11 Tf 60 {680 - n * 19} Td ({words(r, 13)}) Tj ET")
        lines.append(f"0.75 0.27 0.18 rg 60 60 {60 + p * 40} 6 re f")
        content = "\n".join(lines)
        objects.append(f"<</Length {len(content)}>>stream\n{content}\nendstream")
        objects.append(f"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F 3 0 R>>>>/Contents {len(objects)} 0 R>>")
        kids.append(f"{len(objects)} 0 R")
    objects[1] = f"<</Type/Pages/Count {pages}/Kids[{' '.join(kids)}]>>"
    lock = ""
    if locked:
        # Nothing here is really locked: a file that says so is refused before anything else of it is read.
        objects.append(f"<</Filter/Standard/V 1/R 2/P -44/O<{'5a' * 32}>/U<{'a5' * 32}>>>")
        lock = f"/Encrypt {len(objects)} 0 R/ID[<{'01' * 16}><{'01' * 16}>]"
    out, at = b"%PDF-1.4\n", []
    for n, o in enumerate(objects, 1):
        at.append(len(out))
        out += f"{n} 0 obj\n{o}\nendobj\n".encode()
    table = "".join(f"{a:010} 00000 n \n" for a in at)
    out += f"xref\n0 {len(at) + 1}\n0000000000 65535 f \n{table}trailer\n<</Size {len(at) + 1}/Root 1 0 R/Info 4 0 R{lock}>>\nstartxref\n{len(out)}\n%%EOF\n".encode()
    to.write_bytes(out)


def comic(to, title, author, series, number, ground, a, b):
    r = random.Random(title)
    with zipfile.ZipFile(to, "w") as z:
        z.writestr("ComicInfo.xml", f"<ComicInfo><Title>{title}</Title><Writer>{author}</Writer><Series>{series}</Series><Number>{number}</Number></ComicInfo>")
        for p in range(8):
            if p == 0:
                z.writestr("p00.jpg", cover(title, author, ground, a, b, "hills"))
                continue
            image = Image.new("RGB", (900, 1350), "#f7f3ea")
            d = ImageDraw.Draw(image)
            for box in [(40, 40, 860, 440), (40, 470, 430, 880), (460, 470, 860, 880), (40, 910, 860, 1310)]:
                panel = Image.new("RGB", (box[2] - box[0], box[3] - box[1]), r.choice([ground, a, b]))
                drawing(ImageDraw.Draw(panel), r.choice(["sun", "waves", "hills", "moon"]), *panel.size, a, b, r)
                image.paste(panel, box[:2])
                d.rectangle(box, outline="#1b1b1b", width=6)
            out = io.BytesIO()
            image.save(out, "JPEG", quality=88)
            z.writestr(f"p{p:02}.jpg", out.getvalue())


def main():
    to = pathlib.Path(sys.argv[1])
    (to / "shelf").mkdir(parents=True, exist_ok=True)
    shelf = to / "shelf"
    for n, (title, author, series, number, ground, a, b, kind) in enumerate(BOOKS):
        epub(shelf / f"{n:02}.epub", title, author, series, number, cover(title, author, ground, a, b, kind))
    # One without a cover: the app draws it one.
    epub(shelf / "08.epub", "Letters to a Lighthouse", "Edda Marrowby", "", 0, None)
    pdf(shelf / "09.pdf", "Bread for Forty", "Edda Marrowby", 12)
    pdf(shelf / "10.pdf", "Knots, Splices and Hitches", "Halvard Finch", 9)
    comic(shelf / "11.cbz", "Captain Pebble", "Juno Tarrow", "Captain Pebble", 1, "#1d3b6b", "#ffcf4a", "#f4f1e8")
    comic(shelf / "12.cbz", "Captain Pebble and the Fog", "Juno Tarrow", "Captain Pebble", 2, "#5b3a78", "#7fd6c2", "#f7e6cf")
    pdf(to / "locked.pdf", "The Locked Drawer", "Nobody", 2, locked=True)
    (to / "damaged.epub").write_bytes((shelf / "00.epub").read_bytes()[:900])


main()
