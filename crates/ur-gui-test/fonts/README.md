# Test fonts

Used by the tests only; they are not part of any crate that applications use.
Each is reduced to the characters that tests need with fontTools' `subset`, and
otherwise unchanged except as noted. The first three have printable ASCII, Latin-1
and common punctuation, those for other scripts little more than the texts in
`ur_gui_test::fonts::SCRIPTS`.

| File | From | License | Why |
| --- | --- | --- | --- |
| `Inter.ttf` | Inter 4.1, hinting instructions removed | [SIL Open Font License 1.1](Inter.LICENSE.txt) | TrueType outlines for the automatic hinter |
| `DejaVuSans.ttf` | DejaVu Sans 2.37, with two more symbols (U+2192, U+2713) | [Bitstream Vera and Arev licenses](DejaVuSans.LICENSE.txt) | TrueType outlines with instructions |
| `TeXGyreHeros.otf` | TeX Gyre Heros 2.004 | [GUST Font License](https://tug.org/fonts/licenses/GUST-FONT-LICENSE.txt), that is LPPL 1.3c or later | PostScript outlines |
| `DejaVuSans-Bold.ttf` | DejaVu Sans Bold 2.37 | As DejaVu Sans | A family with a bold font of its own |
| `InterVariable.ttf` | Inter 4.1, hinting instructions removed | As Inter | A variable font, with axes for weight and optical size |
| `NotoSansArabic.ttf` | Noto Sans Arabic 2.013, the regular instance | [SIL Open Font License 1.1](Noto.LICENSE.txt) | Joined letters, right to left |
| `NotoSansHebrew.ttf` | Noto Sans Hebrew, the regular instance | As above | Right to left |
| `NotoSansDevanagari.ttf` | Noto Sans Devanagari, the regular instance | As above | Reordered and combined letters |
| `NotoSansThai.ttf` | Noto Sans Thai, the regular instance | As above | Marks in two levels |
| `NotoSansCJKjp.otf` | Noto Sans CJK JP 2.004, the regular instance | As above | Line breaks without spaces |
| `NotoColorEmoji.ttf` | Noto Color Emoji 2.051 | [SIL Open Font License 1.1](Noto.LICENSE.txt) | Glyphs as images, and emoji of several characters |
| `TestColor.ttf` | `make_color_fonts.py` | Part of ur-gui | Glyphs as layers, gradients and combinations of them |
| `TestImages.ttf` | `make_color_fonts.py` | Part of ur-gui | Images in the format of macOS, in two sizes |

TeX Gyre Heros: copyright 2006, 2009 B. Jackowski and J.M. Nowacki, on behalf of
the TeX users groups. The complete original fonts are available from
<https://www.gust.org.pl/projects/e-foundry/tex-gyre>.
