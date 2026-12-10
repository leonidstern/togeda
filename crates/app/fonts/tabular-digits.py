"""Narrows the bundled Inter's `tnum` to digits and signs and names it "Togeda Inter" (Leo 2026-12-03, "use tabular
numbers").

Inter 4's tnum also makes the space, hyphen, period, comma, colon, brackets and math signs tabular, so with tnum on
every text (kit/theme.rs `features`) "plug-ins" read "plug - ins". After this, tnum touches only the digits (and their
stylistic variants), plus, minus and plus-minus: numbers line up, words keep Inter's own spacing. Its own family name keeps an
Inter installed on the computer (with the full tnum, or another version) from standing in for it. Run it again on a new
Inter, from this folder: `pip install fonttools && python3 tabular-digits.py`. Inter's license (OFL, no reserved
font name) allows the change.
"""
from fontTools.ttLib import TTFont

DIGITS = ("zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine")
SIGNS = {"plus", "minus", "plusminus"}

def keep(glyph):
    base = glyph.split(".")[0]
    return base in DIGITS or base in SIGNS

for name in ("Inter-Regular.ttf", "Inter-Medium.otf"):
    font = TTFont(name)
    gsub = font["GSUB"].table
    for rec in gsub.FeatureList.FeatureRecord:
        if rec.FeatureTag != "tnum":
            continue
        for index in rec.Feature.LookupListIndex:
            for sub in gsub.LookupList.Lookup[index].SubTable:
                sub.mapping = {k: v for k, v in sub.mapping.items() if keep(k)}
    for rec in font["name"].names:
        text = rec.toUnicode()
        if rec.nameID in (1, 4, 16, 21) and text.startswith("Inter"):
            rec.string = "Togeda " + text
        elif rec.nameID in (3, 6) and "Inter-" in text and "TogedaInter-" not in text:
            rec.string = text.replace("Inter-", "TogedaInter-")
    if "CFF " in font:
        cff = font["CFF "].cff
        cff.fontNames = [n if n.startswith("Togeda") else "Togeda" + n for n in cff.fontNames]
    font.save(name)
    print(name, "tnum narrowed to digits and signs, named Togeda Inter")
