#!/usr/bin/env python3
"""Regenerates the bundled demo EPUBs and the sample.

Original text, original cover art. Run from the repository root:
    python3 scripts/make_demo_assets.py
"""

from pathlib import Path
import html
import zipfile

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"

BOOKS = [
    ("lantern", "The Lantern Keeper", "Mara Ellison",
     "A keeper of lights, a town that forgot the dark, and the winter the lamps went out.",
     "Brine Harbor", "#1f3a34", "#e9dfc6"),
    ("tide", "Notes from the Tide", "Jonah Park",
     "Twelve walks along a shoreline, and what the water left behind each morning.",
     "Field Notes", "#24344d", "#e8e2d2"),
    ("quiet", "A Field Guide to Quiet", "Ines Duarte",
     "Small rooms, long afternoons, and the practice of listening past the noise.",
     "Casa Verde", "#5a3a2a", "#f0e6d2"),
    ("cities", "Paper Cities", "Noor Haddad",
     "A cartographer draws towns that do not exist, until one of them writes back.",
     "Atlas & Co.", "#4a2d42", "#efe3d2"),
    ("cartographer", "The Cartographer's Daughter", "Elian Voss",
     "Every map hides a road the maker walked alone. She means to find it.",
     "Northline", "#3b4227", "#ece2cc"),
]

CHAPTERS = [
    ("The First Light", [
        "The lamp room smelled of oil and cold iron. Outside, the harbor lay flat as a plate, and the gulls had gone to wherever gulls go when the weather turns.",
        "Mara climbed the last stair with the can in one hand and counted the windows as she always did. Nine. Eight. Seven. The count was a small ceremony, and ceremonies kept the hands steady.",
        "She had inherited the work from a man who never explained it. Light the wick at dusk. Trim it at midnight. Let it burn until the first grey line of morning. The rest, he said, is weather.",
    ]),
    ("What the Water Kept", [
        "By noon the fog had lifted enough to show the far buoy, and with it a rowboat that had not been there the night before.",
        "She watched it from the gallery for a long time. No oars. No painter trailing in the water. Just a clean white shape, turning slowly, as if it were deciding which way to be lost.",
        "There were rules about wrecks, and rules about strangers, and the two sets of rules disagreed. She took the stairs down anyway.",
    ]),
    ("A Small Reckoning", [
        "The town kept its accounts in a ledger bound with green thread. Every lamp lit was a line. Every lamp missed was a line too, drawn through with a ruler so the mistake could still be read.",
        "Mara opened the ledger at the last page and found her own name written there, in a hand that was not her own, under a date that had not happened yet.",
        "She closed the book. Then, because the room was cold and the light was honest, she opened it again.",
    ]),
]

BOAT_SVG = """<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="600" viewBox="0 0 1200 600">
<rect width="1200" height="600" fill="#e7dcc3"/>
<circle cx="880" cy="170" r="74" fill="#d9c9a8" opacity="0.75"/>
<path d="M0 402 Q150 374 300 402 T600 402 T900 402 T1200 402 V600 H0 Z" fill="#c9bda0" opacity="0.5"/>
<path d="M0 462 Q170 430 340 462 T680 462 T1020 462 T1360 462 V600 H0 Z" fill="#a9b3ab" opacity="0.55"/>
<path d="M0 522 Q200 492 400 522 T800 522 T1200 522 V600 H0 Z" fill="#7c8a84" opacity="0.45"/>
<path d="M424 398 L780 398 L726 468 L482 468 Z" fill="#26332f"/>
<path d="M452 410 L748 410" stroke="#e9dfc6" stroke-opacity="0.55" stroke-width="4"/>
<path d="M602 398 L602 300" stroke="#26332f" stroke-width="5"/>
<path d="M606 306 Q676 342 606 372 Z" fill="#26332f" opacity="0.8"/>
</svg>"""


def boat_png(width=1200, height=600):
    """A flat-colour illustration, encoded without third-party imaging libraries."""
    import struct, zlib

    sky = (231, 220, 195)
    sun = (217, 201, 168)
    bands = [((201, 189, 160), 402, 34), ((169, 179, 171), 462, 38), ((124, 138, 132), 522, 44)]
    dark = (38, 51, 47)
    light = (233, 223, 198)

    rows = []
    for y in range(height):
        row = bytearray()
        for x in range(width):
            colour = sky
            if (x - 880) ** 2 + (y - 170) ** 2 < 74 ** 2:
                colour = sun
            for color, top, amplitude in bands:
                if y >= top + amplitude * (0.5 + 0.5 * __import__("math").sin(x / 90.0)):
                    colour = color
            # Hull and sail, drawn as simple solid shapes.
            if 424 <= x <= 780 and 398 <= y <= 468:
                edge = (y - 398) / 70.0
                inset = 0 if edge < 0.55 else (edge - 0.55) * 190.0
                if 424 + inset <= x <= 780 - inset:
                    colour = dark
            if abs(x - 602) <= 2 and 300 <= y <= 398:
                colour = dark
            if 606 <= x <= 676 and 306 <= y <= 372 and (x - 606) <= (372 - y) * 1.6:
                colour = dark
            if 452 <= x <= 748 and 408 <= y <= 413:
                colour = light
            row.extend(colour)
        rows.append(bytes(row))

    raw = b"".join(b"\x00" + row for row in rows)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def q(text: str) -> str:
    return html.escape(text)


def build_book(slug, title, author, description, publisher, bg, ink, destination: Path):
    chapters = CHAPTERS
    items = "".join(
        f'<item id="ch{i}" href="Text/ch{i}.xhtml" media-type="application/xhtml+xml"/>'
        for i in range(len(chapters))
    )
    if slug == "lantern":
        items += '\n  <item id="boat" href="Images/boat.png" media-type="image/png"/>'
    spine = "".join(f'<itemref idref="ch{i}"/>' for i in range(len(chapters)))
    nav = "".join(f'<li><a href="Text/ch{i}.xhtml">{q(t)}</a></li>' for i, (t, _) in enumerate(chapters))

    opf = f'''<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
 <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:identifier id="uid">urn:uuid:the-last-reader-{slug}</dc:identifier>
  <dc:title>{q(title)}</dc:title>
  <dc:creator>{q(author)}</dc:creator>
  <dc:language>en</dc:language>
  <dc:publisher>{q(publisher)}</dc:publisher>
  <dc:description>{q(description)}</dc:description>
  <meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>
 </metadata>
 <manifest>
  <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
  {items}
 </manifest>
 <spine>{spine}</spine>
</package>'''

    nav_doc = f'''<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<head><title>Contents</title></head>
<body><nav epub:type="toc"><h1>Contents</h1><ol>{nav}</ol></nav></body></html>'''


    with zipfile.ZipFile(destination, "w") as z:
        z.writestr("mimetype", "application/epub+zip", compress_type=zipfile.ZIP_STORED)
        z.writestr("META-INF/container.xml", '''<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
 <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>''', compress_type=zipfile.ZIP_DEFLATED)
        z.writestr("OEBPS/content.opf", opf, compress_type=zipfile.ZIP_DEFLATED)
        z.writestr("OEBPS/nav.xhtml", nav_doc, compress_type=zipfile.ZIP_DEFLATED)
        if slug == "lantern":
            z.writestr("OEBPS/Images/boat.png", boat_png(), compress_type=zipfile.ZIP_STORED)

        for index, (chapter_title, paragraphs) in enumerate(chapters):
            body = ""
            for at, paragraph in enumerate(paragraphs):
                body += f"<p>{q(paragraph)}</p>\n"
                if slug == "lantern" and index == 1 and at == 0:
                    body += '<img src="../Images/boat.png" alt="A rowboat alone in the fog"/>\n'
            chapter = f'''<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>{q(chapter_title)}</title></head>
<body><h1>{q(chapter_title)}</h1>{body}</body></html>'''
            z.writestr(f"OEBPS/Text/ch{index}.xhtml", chapter, compress_type=zipfile.ZIP_DEFLATED)


def main():
    (ASSETS / "demo").mkdir(parents=True, exist_ok=True)
    for book in BOOKS:
        build_book(*book, ASSETS / "demo" / f"{book[0]}.epub")
        print("wrote", book[0])
    (ASSETS / "sample.epub").write_bytes((ASSETS / "demo" / "lantern.epub").read_bytes())


if __name__ == "__main__":
    main()
