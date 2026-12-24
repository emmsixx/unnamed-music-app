"""Produce the desktop faces from the Google Sans Flex variable TTF."""

import argparse
from pathlib import Path

from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

ASSETS = Path(__file__).resolve().parents[1] / "apps/desktop/assets/google-sans-flex"
FACES = [(400, 14, "Regular"), (500, 16, "Medium"), (600, 28, "SemiBold")]


def render(source, destination):
    for weight, size, style in FACES:
        with TTFont(source, recalcTimestamp=False) as face:
            axes = {"wght": weight, "opsz": size, "slnt": 0, "wdth": 100, "ROND": 0}
            instantiateVariableFont(face, axes, inplace=True)
            # Keep a single typographic family (16/17) and unique legacy
            # family names (1/2) for the two non-regular weights.
            names = face["name"]
            family = "Google Sans Flex"
            postscript = f"GoogleSansFlex-{style}"
            version = names.getDebugName(5).split(";")[0].removeprefix("Version ")
            for name_id in (1, 2, 3, 4, 6, 16, 17, 25):
                names.removeNames(nameID=name_id)
            for name_id, value in {
                1: family if weight == 400 else f"{family} {style}",
                2: "Regular",
                3: f"{version};GOOG;{postscript}",
                4: f"{family} {style}",
                6: postscript,
                16: family,
                17: style,
            }.items():
                names.setName(value, name_id, 3, 1, 1033)
            face.save(destination / f"{postscript}.ttf")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="Google Sans Flex variable TTF")
    render(parser.parse_args().source, ASSETS)
