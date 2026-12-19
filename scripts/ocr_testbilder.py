"""Testbilder für die Texterkennung (nur für den temporären OCR-Test)."""
import os
import sys

from PIL import Image, ImageDraw, ImageFont

out = sys.argv[1]
os.makedirs(out, exist_ok=True)

FONTS = [
    "/System/Library/Fonts/SFNS.ttf",
    "/System/Library/Fonts/Helvetica.ttc",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
]


def font(px):
    for f in FONTS:
        if os.path.exists(f):
            try:
                return ImageFont.truetype(f, px)
            except OSError:
                pass
    return ImageFont.load_default(px)


TEXT = [
    "Größere Änderungen an der Übersicht folgen später.",
    "Bitte prüfe die Rechnung Nr. 2024-0815 bis Freitag.",
    "The quick brown fox jumps over the lazy dog.",
    "E-Mail: test@example.com · Preis: 19,99 €",
]


def page(name, lines, px, scale=2, fg=(30, 30, 30), bg=(255, 255, 255), w=None, pad=12):
    f = font(px * scale)
    lh = int(px * 1.5 * scale)
    width = w or int(max(f.getlength(t) for t in lines) + pad * 2 * scale)
    im = Image.new("RGB", (width, lh * len(lines) + pad * 2 * scale), bg)
    d = ImageDraw.Draw(im)
    for i, t in enumerate(lines):
        d.text((pad * scale, pad * scale + i * lh), t, font=f, fill=fg)
    im.save(os.path.join(out, name))
    return im


# 1) Normaler Text, Retina (13 pt → 26 px)
page("01_hell_retina.png", TEXT, 13)
# 2) Dark Mode, Retina
page("02_dunkel_retina.png", TEXT, 13, fg=(225, 225, 230), bg=(30, 30, 34))
# 3) Eine einzelne kurze Zeile (kleiner Bereich)
page("03_eine_zeile.png", ["Rechnungsnummer: RE-48213"], 13, pad=4)
# 4) Ohne Retina (1x), kleine Schrift
page("04_klein_1x.png", TEXT, 11, scale=1)
# 5) Großer Bereich (fast Vollbild Retina) mit kleinem Text an mehreren Stellen
big = Image.new("RGB", (2880, 1800), (246, 246, 248))
d = ImageDraw.Draw(big)
f = font(26)
for i, (x, y) in enumerate([(60, 60), (1500, 300), (200, 900), (1700, 1500)]):
    d.text((x, y), TEXT[i], font=f, fill=(40, 40, 40))
big.save(os.path.join(out, "05_vollbild_klein.png"))
# 6) Zwei Spalten / Tabelle
tab = Image.new("RGB", (1400, 300), (255, 255, 255))
d = ImageDraw.Draw(tab)
f = font(26)
rows = [("Artikel", "Menge", "Preis"), ("Kaffeebohnen", "2", "12,50 €"), ("Milch", "6", "5,94 €"), ("Summe", "", "18,44 €")]
for r, cols in enumerate(rows):
    for c, t in enumerate(cols):
        d.text((40 + c * 480, 30 + r * 60), t, font=f, fill=(20, 20, 20))
tab.save(os.path.join(out, "06_tabelle.png"))
# 7) Farbiger Hintergrund (Button / Banner)
page("07_farbig.png", ["Jetzt kostenlos testen", "Angebot gilt bis 31.12."], 15, fg=(255, 255, 255), bg=(88, 86, 214))
print("Testbilder:", sorted(os.listdir(out)))
