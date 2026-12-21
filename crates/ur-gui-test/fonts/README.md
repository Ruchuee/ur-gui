# Test fonts

Used by the tests only; they are not part of any crate that applications use.
Each is reduced to printable ASCII, Latin-1 and common punctuation with
fontTools' `subset`, and otherwise unchanged except as noted.

| File | From | License | Why |
| --- | --- | --- | --- |
| `Inter.ttf` | Inter 4.1, hinting instructions removed | [SIL Open Font License 1.1](Inter.LICENSE.txt) | TrueType outlines for the automatic hinter |
| `DejaVuSans.ttf` | DejaVu Sans 2.37, with two more symbols (U+2192, U+2713) | [Bitstream Vera and Arev licenses](DejaVuSans.LICENSE.txt) | TrueType outlines with instructions |
| `TeXGyreHeros.otf` | TeX Gyre Heros 2.004 | [GUST Font License](https://tug.org/fonts/licenses/GUST-FONT-LICENSE.txt), that is LPPL 1.3c or later | PostScript outlines |

TeX Gyre Heros: copyright 2006, 2009 B. Jackowski and J.M. Nowacki, on behalf of
the TeX users groups. The complete original fonts are available from
<https://www.gust.org.pl/projects/e-foundry/tex-gyre>.
