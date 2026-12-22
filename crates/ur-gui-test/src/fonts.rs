//! Fonts that come with the tests, so that these do not depend on what is installed. They
//! only have a few characters.

use ur_gui::text::{Font, FontId, Fonts};

/// TrueType outlines without hinting instructions, which are left to the automatic hinter.
pub const INTER: &str = "Inter";
/// TrueType outlines with instructions, which only work at whole sizes.
pub const DEJAVU: &str = "DejaVu Sans";
/// PostScript outlines.
pub const HEROS: &str = "TeX Gyre Heros";

/// One file for all weights, with different shapes for small and large text.
pub const INTER_VARIABLE: &str = "Inter Variable";
/// Fonts that need more than one glyph per character. They only have what the texts in
/// [`SCRIPTS`] are made of.
pub const ARABIC: &str = "Noto Sans Arabic";
pub const HEBREW: &str = "Noto Sans Hebrew";
pub const DEVANAGARI: &str = "Noto Sans Devanagari";
pub const THAI: &str = "Noto Sans Thai";
pub const JAPANESE: &str = "Noto Sans CJK JP";

/// Glyphs made of layers, gradients and combinations of them.
pub const COLOR: &str = "Test Color";
/// A glyph that is an image, in two sizes.
pub const IMAGES: &str = "Test Images";
/// Emoji as images, some of them for several characters.
pub const EMOJI: &str = "Noto Color Emoji";

/// Texts in all kinds of scripts, and the fonts for them.
pub const SCRIPTS: [(&str, &str); 5] = [
    (ARABIC, "السلام عليكم"),
    (HEBREW, "שלום עולם"),
    (DEVANAGARI, "नमस्ते दुनिया"),
    (THAI, "สวัสดีชาวโลก"),
    (JAPANESE, "日本語の文字"),
];

/// Makes the test fonts available by name, and no others.
///
/// # Panics
///
/// If one of them cannot be read.
pub fn load_fonts(fonts: &mut Fonts) {
    let files: [(&str, &'static [u8]); 13] = [
        (INTER, include_bytes!("../fonts/Inter.ttf")),
        (DEJAVU, include_bytes!("../fonts/DejaVuSans.ttf")),
        // Of the same family.
        (DEJAVU, include_bytes!("../fonts/DejaVuSans-Bold.ttf")),
        (HEROS, include_bytes!("../fonts/TeXGyreHeros.otf")),
        (INTER_VARIABLE, include_bytes!("../fonts/InterVariable.ttf")),
        (ARABIC, include_bytes!("../fonts/NotoSansArabic.ttf")),
        (HEBREW, include_bytes!("../fonts/NotoSansHebrew.ttf")),
        (
            DEVANAGARI,
            include_bytes!("../fonts/NotoSansDevanagari.ttf"),
        ),
        (THAI, include_bytes!("../fonts/NotoSansThai.ttf")),
        (JAPANESE, include_bytes!("../fonts/NotoSansCJKjp.otf")),
        (COLOR, include_bytes!("../fonts/TestColor.ttf")),
        (IMAGES, include_bytes!("../fonts/TestImages.ttf")),
        (EMOJI, include_bytes!("../fonts/NotoColorEmoji.ttf")),
    ];
    for (name, data) in files {
        let families = fonts.load(data).expect("the test font is broken");
        assert_eq!(families, [name]);
    }
    // Nothing may depend on the system.
    fonts.use_system_fonts(false);
    fonts.set_language("en");
    let families = SCRIPTS.map(|(family, _)| family);
    fonts.set(
        FontId::DEFAULT,
        families
            .into_iter()
            .fold(Font::new([INTER]), Font::or)
            .or(EMOJI),
    );
}
