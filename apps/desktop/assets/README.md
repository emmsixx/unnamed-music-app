# Desktop assets

GPUI loads these assets from the executable. Building and running the desktop app requires no font installation or network access for the interface.

## Google Sans Flex

The three static faces come from [Google Sans Flex 5.000](https://github.com/googlefonts/googlesans-flex/releases/tag/v5.000) as distributed by [Google Fonts](https://github.com/google/fonts/tree/main/ofl/googlesansflex). The [SIL Open Font License](google-sans-flex/OFL.txt) travels with them. The variable source has SHA-256 `a9ac770798857d5e8ac593ced42b22e40a7c08cec98319f92b0eccc2783a77ba`.

The native text backends select weight by family name. Each face also fixes an optical size for its role.

| Face | Weight | Optical size | Role |
| --- | ---: | ---: | --- |
| Regular | 400 | 14 | Body, metadata and clocks |
| Medium | 500 | 16 | Titles and labels |
| SemiBold | 600 | 28 | Headings |

To regenerate the faces, install fontTools 4.57.0 and run this command at the repository root with the downloaded variable font.

```sh
python3 scripts/instance-desktop-fonts.py 'GoogleSansFlex[ROND,opsz,slnt,wdth,wght].ttf'
```

## Material Symbols

The [Rounded symbols](https://github.com/google/material-design-icons/tree/master/symbols/web) use the [Apache 2.0 license](symbols/LICENSE). Each SVG comes from `symbols/web/<name>/materialsymbolsrounded/<name>_24px.svg` or its `_fill1_24px.svg` variant. The local filenames omit the size. [The asset registry](../src/symbols.rs) embeds the selected files and both licenses.

## Original artwork

The turntable, scalloped shape, [progress wave](progress-wave.svg) and desktop icon are original SVGs. The wave repeats every 32px so the seek bar can scroll it seamlessly. Run `./scripts/render-icons.sh` from the repository root to rebuild the Windows and Linux ICO from [icon.svg](icon.svg). The iPhone icon has a separate source.
