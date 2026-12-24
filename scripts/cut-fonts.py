#!/usr/bin/env python3
"""Cut the desktop's static faces from the variable Google Sans Flex.

Only needed when changing the typeface. GPUI matches a family by separate
static faces, so the variable axes have to be fixed ahead of time. Builds use
the checked-in output.

    python3 scripts/cut-fonts.py GoogleSansFlex.ttf   # needs fonttools

Take the source from https://github.com/googlefonts/googlesans-flex.
"""
import sys
from pathlib import Path

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

TEXT = "Google Sans Flex"
# Google names its static optical sizes the same way.
HEADLINE = "Google Sans Flex 32pt"
# file, family, optical size, weight, roundness
FACES = [
    ("text-regular", TEXT, 16, 400, 0),
    ("text-medium", TEXT, 16, 500, 0),
    ("text-bold", TEXT, 16, 700, 0),
    ("headline-medium", HEADLINE, 32, 500, 100),
]
STYLES = {400: "Regular", 500: "Medium", 700: "Bold"}


def rename(font, family, weight):
    style = STYLES[weight]
    linked = weight in (400, 700)
    names = {
        1: family if linked else f"{family} {style}",
        2: style if linked else "Regular",
        4: f"{family} {style}",
        6: f"{family}-{style}".replace(" ", ""),
        # Group the medium weight with its siblings on every platform.
        16: None if linked else family,
        17: None if linked else style,
    }
    table = font["name"]
    copyright = table.getDebugName(0)
    for record in list(table.names):
        if record.nameID in (3, 21, 22, 25) or record.nameID > 25 or names.get(record.nameID, 0) is None:
            table.names.remove(record)
    for identifier, text in names.items():
        if text:
            table.setName(text, identifier, 3, 1, 0x409)
    assert table.getDebugName(0) == copyright
    os2 = font["OS/2"]
    os2.usWeightClass = weight
    # Bits: 0 italic, 5 bold, 6 regular.
    os2.fsSelection = os2.fsSelection & ~0b110_0001 | (0x20 if weight == 700 else 0x40)
    font["head"].macStyle = int(weight == 700)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    out = Path(__file__).resolve().parent.parent / "apps/desktop/assets/fonts"
    out.mkdir(parents=True, exist_ok=True)
    for file, family, size, weight, roundness in FACES:
        axes = {"opsz": size, "wght": weight, "ROND": roundness, "wdth": 100, "slnt": 0}
        # Keep output reproducible for the same source and fonttools release.
        source = TTFont(sys.argv[1], recalcTimestamp=False)
        font = instancer.instantiateVariableFont(source, axes)
        rename(font, family, weight)
        for table in ("STAT", "DSIG", "avar", "MVAR"):
            if table in font:
                del font[table]
        font.save(out / f"{file}.ttf")
        print(f"{file}: {(out / f'{file}.ttf').stat().st_size} bytes")


if __name__ == "__main__":
    main()
